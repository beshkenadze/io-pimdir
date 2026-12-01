//! Committed evidence for reconciliation without projecting a collection.

use alloc::{string::String, vec::Vec};

use rusqlite::{Params, Row, named_params};

use crate::{
    client::{PimdirError, PimdirSourceStore, PimdirStore, rows},
    codec,
    object::PimdirHash,
    placement::{PimdirFlags, PimdirHandle, PimdirLinkId},
    sql,
};

/// The endpoint fields of an item with a bodyless base on both sides.
pub struct PimdirBodylessChange {
    /// The link requested by the caller.
    pub link: PimdirLinkId,
    /// The source's handle.
    pub source_handle: PimdirHandle,
    /// The target's handle.
    pub target_handle: PimdirHandle,
    /// The target's base revision.
    pub target_revision: Option<String>,
    /// The target's base flags, possibly unknown.
    pub target_flags: PimdirFlags,
}

impl PimdirStore {
    /// Visits the bodies of nondeleted items in the collection.
    pub fn visit_shared_bodies(
        &self,
        collection: &str,
        visit: impl FnMut(PimdirLinkId, PimdirHash) -> Result<(), PimdirError>,
    ) -> Result<(), PimdirError> {
        self.visit_hashes(
            sql::SHARED_BODIES,
            named_params! { ":collection": collection },
            visit,
        )
    }

    /// Visits previously recorded item conflict bodies, including tombstones.
    pub fn visit_divergence_bodies(
        &self,
        collection: &str,
        visit: impl FnMut(PimdirLinkId, PimdirHash) -> Result<(), PimdirError>,
    ) -> Result<(), PimdirError> {
        self.visit_hashes(
            sql::HUB_DIVERGENCES,
            named_params! { ":collection": collection },
            visit,
        )
    }

    /// Visits cross-source conflict candidates with both bodies held, for which
    /// the target has no independent binding conflict.
    pub fn visit_hub_conflicts(
        &self,
        collection: &str,
        source: &str,
        target: &str,
        visit: impl FnMut(PimdirLinkId, PimdirHash) -> Result<(), PimdirError>,
    ) -> Result<(), PimdirError> {
        self.visit_hashes(
            sql::HUB_CONFLICTS,
            named_params! { ":collection": collection, ":source": source, ":target": target },
            visit,
        )
    }

    fn visit_hashes(
        &self,
        statement: &str,
        params: impl Params,
        mut visit: impl FnMut(PimdirLinkId, PimdirHash) -> Result<(), PimdirError>,
    ) -> Result<(), PimdirError> {
        let mut statement = self.conn.prepare(statement)?;
        let mut rows = statement.query(params)?;
        while let Some(row) = rows.next()? {
            visit(PimdirLinkId(row.get(0)?), PimdirHash(row.get(1)?))?;
        }
        Ok(())
    }

    /// Selects the named links with bodyless acknowledged bases on both sides.
    /// The caller can bound the result by passing a batch of distinct links.
    pub fn bodyless_changes(
        &self,
        collection: &str,
        source: &str,
        target: &str,
        links: &[&str],
    ) -> Result<Vec<PimdirBodylessChange>, PimdirError> {
        Ok(rows(
            &self.conn,
            sql::BODYLESS_CHANGES,
            named_params! {
                ":collection": collection, ":source": source, ":target": target,
                ":links": serde_json::to_string(links)?,
            },
            |row: &Row| {
                let flags: Option<String> = row.get(4)?;
                Ok(PimdirBodylessChange {
                    link: PimdirLinkId(row.get(0)?),
                    source_handle: PimdirHandle(row.get(1)?),
                    target_handle: PimdirHandle(row.get(2)?),
                    target_revision: row.get(3)?,
                    target_flags: codec::flags_from_json(flags.as_deref()),
                })
            },
        )?)
    }
}

impl PimdirSourceStore {
    /// Visits the keys with item-wide or binding conflicts on this source,
    /// excluding tombstones, which take precedence in the projection.
    pub fn visit_conflicted_links(
        &self,
        collection: &str,
        mut visit: impl FnMut(PimdirLinkId) -> Result<(), PimdirError>,
    ) -> Result<(), PimdirError> {
        let mut statement = self.conn.prepare(sql::CONFLICTED_LINKS)?;
        let mut rows = statement.query(named_params! {
            ":collection": collection, ":source": self.source(),
        })?;
        while let Some(row) = rows.next()? {
            visit(PimdirLinkId(row.get(0)?))?;
        }
        Ok(())
    }

    /// Counts non-retained items and how many have an acknowledged base on this
    /// source. Still-bound tombstones count.
    pub fn bound_item_counts(&self, collection: &str) -> Result<(u64, u64), PimdirError> {
        Ok(self.conn.query_row(
            sql::BOUND_ITEM_COUNTS,
            named_params! { ":collection": collection, ":source": self.source() },
            |row| Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64)),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{collection::PimdirCollectionId, load::PimdirLoadScope};
    use alloc::vec;

    #[test]
    fn narrow_read_state_matches_the_whole_load_and_works_without_hub_tables() {
        let dir = tempfile::tempdir().unwrap();
        let store = PimdirStore::open(dir.path()).unwrap().for_source("left");
        let key = PimdirCollectionId("mail".into());
        store.ensure_collection(&key, "message/rfc822").unwrap();
        store.conn.execute_batch(
            "INSERT INTO sources (collection, source, checkpoint, covered_since, covered_at,
                                  round, round_started_at, round_cursor, round_checkpoint, round_band)
             VALUES ('mail', 'left', X'6370', '2026-10-01', '2026-10-10',
                     3, '2026-11-01', X'6e657874', X'68656164', 1);
             INSERT INTO items (collection, link_id, seq, level) VALUES ('mail', 'id', 1, 1);
             INSERT INTO bindings (collection, link_id, source, handle, base_present)
             VALUES ('mail', 'id', 'left', 'handle', 1);",
        ).unwrap();

        let whole = store.load(&key, &PimdirLoadScope::All).unwrap();
        assert_eq!(whole.placements.len(), 1);
        assert!(whole.coverage.is_some());
        assert!(whole.round.is_some());
        assert_eq!(store.hub_reads(), 1);
        let other = PimdirStore::open(dir.path()).unwrap();
        assert_eq!(other.hub_reads(), 0);

        // A state request must still work when preparing any hub query fails.
        store
            .conn
            .execute_batch("ALTER TABLE items RENAME TO inaccessible_items;")
            .unwrap();
        let state = store.load_sync_state(&key).unwrap();
        assert_eq!(state.checkpoint, whole.checkpoint);
        assert_eq!(state.coverage, whole.coverage);
        assert_eq!(state.round, whole.round);
        for scope in [
            PimdirLoadScope::Handles(vec![]),
            PimdirLoadScope::Links(vec![]),
        ] {
            let empty = store.load(&key, &scope).unwrap();
            assert!(
                empty.placements.is_empty() && empty.held.is_empty() && empty.superseded.is_empty()
            );
            assert_eq!(empty.checkpoint, state.checkpoint);
            assert_eq!(empty.coverage, state.coverage);
            assert_eq!(empty.round, state.round);
        }
        assert_eq!(store.hub_reads(), 1);
    }

    #[test]
    fn narrow_read_scoped_summaries_and_addresses_match_the_whole_hub() {
        let dir = tempfile::tempdir().unwrap();
        let store = PimdirStore::open(dir.path()).unwrap();
        for collection in ["one", "two"] {
            store
                .ensure_collection(collection, "message/rfc822")
                .unwrap();
        }
        store
            .conn
            .execute_batch(
                "INSERT INTO items (collection, link_id, seq, level) VALUES
             ('one', 'dup:x#remote', 1, 1), ('two', 'dup:x#remote', 1, 1), ('one', 'other', 2, 1);
             INSERT INTO mail_summary (collection, link_id, subject) VALUES
             ('one', 'dup:x#remote', 'first'), ('two', 'dup:x#remote', 'sibling'),
             ('one', 'other', 'unrelated');
             INSERT INTO item_address (collection, link_id, role, position, address) VALUES
             ('one', 'dup:x#remote', 'to', 1, 'second@example.test'),
             ('one', 'dup:x#remote', 'to', 0, 'first@example.test'),
             ('two', 'dup:x#remote', 'to', 0, 'sibling@example.test');",
            )
            .unwrap();

        let link = PimdirLinkId("dup:x#remote".into());
        let whole = store.load_hub("one").unwrap();
        assert_eq!(whole.items.len(), 2);
        let scoped = store
            .load_hub_links("one", &[link.clone(), PimdirLinkId("absent".into())])
            .unwrap();
        assert_eq!(scoped.items.len(), 1);
        assert_eq!(scoped.items[&link], whole.items[&link]);
        let Some(crate::summary::PimdirSummary::Mail(summary)) = &scoped.items[&link].summary
        else {
            panic!("missing scoped mail summary");
        };
        assert_eq!(summary.to.len(), 2);
        assert_eq!(summary.to[0].address, "first@example.test");
        assert_eq!(store.hub_reads(), 1);
    }

    #[test]
    fn narrow_read_scoped_summaries_and_addresses_seek_the_link() {
        use rusqlite::StatementStatus;

        let dir = tempfile::tempdir().unwrap();
        let store = PimdirStore::open(dir.path()).unwrap();
        store.ensure_collection("mail", "message/rfc822").unwrap();
        store
            .conn
            .execute_batch(
                "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 4096)
             INSERT INTO items (collection, seq, link_id, level)
             SELECT 'mail', i, 'item-' || i, 1 FROM n;
             INSERT INTO mail_summary (collection, link_id, subject)
             SELECT collection, link_id, '' FROM items;
             INSERT INTO item_address (collection, link_id, role, position, address)
             SELECT collection, link_id, 'to', 0, 'recipient@example.test' FROM items;",
            )
            .unwrap();

        let steps = |sql: &str| {
            let mut statement = store.conn.prepare(sql).unwrap();
            let links = r#"["item-1"]"#;
            let mut rows = statement
                .query(named_params! { ":collection": "mail", ":links": links })
                .unwrap();
            assert_eq!(
                rows.next().unwrap().unwrap().get::<_, String>(0).unwrap(),
                "item-1"
            );
            assert!(rows.next().unwrap().is_none());
            drop(rows);
            statement.get_status(StatementStatus::VmStep)
        };
        for optional in [sql::LOAD_MAIL_SUMMARIES, sql::LOAD_ADDRESSES_BY_LINK] {
            let whole_collection_seek = steps(optional);
            let link_seek = steps(&sql::collection_read(optional, true));
            assert!(
                whole_collection_seek > 4096,
                "control scan took {whole_collection_seek} steps"
            );
            assert!(link_seek < 500, "one-link seek took {link_seek} steps");
        }
    }
}
