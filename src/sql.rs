//! # Canonical SQL
//!
//! The pimdir schema and statements, generated at build time from the
//! specification vendored under spec/ (migrations/storage/ and
//! queries/storage/, one file per statement under read/, queue/ and
//! owner/), so the crate is self-contained and every canonical statement
//! is reachable by name for an implementation holding its own SQLite
//! binding.
//!
//! This crate also supplies operator queries and narrower collection reads.
//!
//! `search` (feature `search`) holds the index's, from
//! migrations/search/ and queries/search/, on the same terms.

#[cfg(feature = "search")]
pub mod search;

include!(concat!(env!("OUT_DIR"), "/canonical.rs"));

/// Declares the crate's own statements and the [`OWN`] index in one
/// expansion, so a statement is added in one place.
macro_rules! statements {
    ($($(#[$doc:meta])* $name:ident = $sql:expr;)*) => {
        $($(#[$doc])* pub const $name: &str = $sql;)*

        /// Every statement of this crate's own, paired with its constant name.
        pub const OWN: &[(&str, &str)] = &[$((stringify!($name), $name)),*];
    };
}

/// Every statement, canonical then this crate's own, paired with its name.
pub fn all() -> impl Iterator<Item = (&'static str, &'static str)> {
    CANONICAL.iter().chain(OWN).copied()
}

// The canonical reads share a nullable scope. The optional OR prevents
// SQLite from seeking both columns of the primary key on a scoped read.
#[cfg(feature = "client")]
pub(crate) fn collection_read(statement: &str, scoped: bool) -> alloc::string::String {
    const OPTIONAL: &str =
        "\n  AND (:links IS NULL OR link_id IN (SELECT value FROM json_each(:links)))";
    const SCOPED: &str = "\n  AND link_id IN (SELECT value FROM json_each(:links))";
    debug_assert!(statement.contains(OPTIONAL));
    statement.replace(OPTIONAL, if scoped { SCOPED } else { "" })
}

// The same witness as binding_from_row: NULL flags do not imply an absent
// base, and old rows can still carry one of the value columns alone.
macro_rules! has_base {
    ($binding:literal) => {
        concat!(
            "(",
            $binding,
            ".base_present <> 0 OR ",
            $binding,
            ".base_flags IS NOT NULL OR ",
            $binding,
            ".base_object IS NOT NULL OR ",
            $binding,
            ".base_revision IS NOT NULL)"
        )
    };
}

statements! {
/// Live items whose shared body is held.
SHARED_BODIES = r#"SELECT link_id, object_hash FROM items
WHERE collection = :collection AND retained_at IS NULL AND deleted = 0
  AND object_hash IS NOT NULL;"#;

/// Previously recorded conflict bodies, including those on live tombstones.
HUB_DIVERGENCES = r#"SELECT link_id, conflict_object FROM items INDEXED BY items_conflicted
WHERE collection = :collection AND retained_at IS NULL AND conflicted = 1
  AND conflict_object IS NOT NULL;"#;

/// Links with an ancestor and a bodyless acknowledged base on both sides.
BODYLESS_CHANGES = concat!(r#"SELECT i.link_id, l.handle, r.handle, r.base_revision, r.base_flags
FROM json_each(:links) a
CROSS JOIN items i
CROSS JOIN bindings l
CROSS JOIN bindings r
WHERE i.collection = :collection AND i.link_id = a.value
  AND i.retained_at IS NULL AND i.deleted = 0 AND i.object_hash IS NULL
  AND l.collection = i.collection AND l.link_id = i.link_id AND l.source = :source
  AND r.collection = i.collection AND r.link_id = i.link_id AND r.source = :target
  AND l.base_object IS NULL AND r.base_object IS NULL AND "#, has_base!("l"),
  " AND ", has_base!("r"), ";");

/// Cross-source conflicts for which both source bindings and both bodies exist.
HUB_CONFLICTS = r#"SELECT i.link_id, i.conflict_object
FROM items i INDEXED BY items_conflicted
CROSS JOIN bindings l
CROSS JOIN bindings r
WHERE i.collection = :collection AND i.conflicted = 1 AND i.retained_at IS NULL
  AND i.deleted = 0 AND i.object_hash IS NOT NULL AND i.conflict_object IS NOT NULL
  AND l.collection = i.collection AND l.link_id = i.link_id AND l.source = :source
  AND r.collection = i.collection AND r.link_id = i.link_id AND r.source = :target
  AND r.conflicted = 0;"#;

/// Item-wide or binding conflicts which can project as conflicts on one side.
CONFLICTED_LINKS = r#"SELECT i.link_id
FROM items i INDEXED BY items_conflicted
CROSS JOIN bindings b
WHERE i.collection = :collection AND i.conflicted = 1 AND i.retained_at IS NULL
  AND i.deleted = 0 AND b.collection = i.collection AND b.link_id = i.link_id
  AND b.source = :source
UNION ALL
SELECT b.link_id
FROM bindings b INDEXED BY bindings_conflicted
CROSS JOIN items i
WHERE b.collection = :collection AND b.conflicted = 1 AND b.source = :source
  AND i.collection = b.collection AND i.link_id = b.link_id
  AND i.retained_at IS NULL AND i.deleted = 0 AND i.conflicted = 0;"#;

/// Non-retained items and those with a base on this source.
BOUND_ITEM_COUNTS = concat!(r#"SELECT count(*), count(b.handle)
FROM items i
LEFT JOIN bindings b ON b.collection = i.collection AND b.link_id = i.link_id
  AND b.source = :source AND "#, has_base!("b"), r#"
WHERE i.collection = :collection AND i.retained_at IS NULL;"#);

/// How many objects are indexed and what they weigh.
OBJECT_STATS = r#"SELECT count(*), coalesce(sum(size), 0) FROM objects;"#;

/// Every hash the index knows, for the diagnosis diffing it against the
/// blob directory; the collector asks per file (STORAGE §5).
LIST_OBJECT_HASHES = r#"SELECT hash FROM objects;"#;

/// The bytes held by objects at least one live item binds.
LIVE_BYTES = r#"SELECT coalesce(sum(size), 0) FROM objects WHERE hash IN
(SELECT object_hash FROM items WHERE object_hash IS NOT NULL AND retained_at IS NULL);"#;

/// One object's stored size.
OBJECT_SIZE = r#"SELECT size FROM objects WHERE hash = :hash;"#;

/// What a purge with this cutoff would retire, and what its bodies weigh.
COUNT_RETAINED_BEFORE = r#"SELECT count(*), coalesce(sum(o.size), 0) FROM items i
LEFT JOIN objects o ON o.hash = i.object_hash
WHERE i.retained_at IS NOT NULL AND i.retained_at < :cutoff;"#;

/// The objects whose stored refcount disagrees with the five pointer columns.
REFCOUNT_DRIFT = r#"WITH refs(hash) AS (
  SELECT object_hash FROM items WHERE object_hash IS NOT NULL
  UNION ALL SELECT conflict_object FROM items WHERE conflict_object IS NOT NULL
  UNION ALL SELECT base_object FROM bindings WHERE base_object IS NOT NULL
  UNION ALL SELECT conflict_object FROM bindings WHERE conflict_object IS NOT NULL
  UNION ALL SELECT object_hash FROM queue WHERE object_hash IS NOT NULL
), counted(hash, n) AS (SELECT hash, count(*) FROM refs GROUP BY hash)
SELECT o.hash, o.refcount, coalesce(c.n, 0) FROM objects o
LEFT JOIN counted c ON c.hash = o.hash
WHERE o.refcount != coalesce(c.n, 0) ORDER BY o.hash;"#;

/// How many minted keys (§9) each collection holds; `GLOB` since `LIKE`
/// is case-insensitive over ASCII.
MINTED_KEYS = r#"SELECT collection, count(*) FROM items
WHERE link_id GLOB 'dup:*' AND deleted = 0 AND retained_at IS NULL
GROUP BY collection ORDER BY collection;"#;

/// The bindings whose item is gone, the one dangling row a repair clears.
DANGLING_BINDINGS = r#"SELECT b.collection, b.link_id, b.source FROM bindings b
WHERE NOT EXISTS (SELECT 1 FROM items i
  WHERE i.collection = b.collection AND i.link_id = b.link_id)
ORDER BY b.collection, b.link_id, b.source;"#;

/// The items whose body is not indexed; reported, never repaired.
DANGLING_ITEM_OBJECTS = r#"SELECT collection, link_id, object_hash FROM items
WHERE object_hash IS NOT NULL AND object_hash NOT IN (SELECT hash FROM objects)
ORDER BY collection, link_id;"#;

/// The queue rows whose body is not indexed; reported, never repaired.
DANGLING_QUEUE_OBJECTS = r#"SELECT id, collection, object_hash FROM queue
WHERE object_hash IS NOT NULL AND object_hash NOT IN (SELECT hash FROM objects)
ORDER BY id;"#;

/// Deletes the bindings whose item is gone: unreachable rows, and the one
/// dangling row a repair can clear without guessing.
DELETE_DANGLING_BINDINGS = r#"DELETE FROM bindings WHERE NOT EXISTS (
  SELECT 1 FROM items i
  WHERE i.collection = bindings.collection AND i.link_id = bindings.link_id);"#;

/// The live items holding no body per collection kind, over the collections
/// of a JSON array: the canonical search `coverage` narrowed to a scope
/// (SEARCH §8.2), which the store's own reads answer too. Files are read
/// from their summary alone, so a bodiless one hides nothing.
COUNT_BODILESS = r#"SELECT c.kind, count(*) FROM items i JOIN collections c ON c.id = i.collection
WHERE i.object_hash IS NULL AND i.deleted = 0 AND i.retained_at IS NULL
  AND c.kind <> 'application/octet-stream'
  AND i.collection IN (SELECT value FROM json_each(:collections))
GROUP BY c.kind;"#;
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;

    use super::all;

    #[test]
    fn no_statement_is_empty_and_every_name_is_unique() {
        let mut names = BTreeSet::new();
        for (name, sql) in all() {
            assert!(!sql.trim().is_empty(), "{name} is empty");
            assert!(names.insert(name), "{name} is declared twice");
        }
    }
}
