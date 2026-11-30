---
cairn: change
id: a-whole-hub-is-read-once-a-change
status: landed
created: 2026-11-30
---
# A whole hub is read once a change of the database

## Why

A consumer reads a collection's whole hub many times between two writes: neverest's reconcile of one mail collection with nothing to change asked for it 43 times, through `load` under `PimdirLoadScope::All` and through `load_hub` (counted on 2026-11-30). Every one decoded every row again. On a store of 77,412 items one read costs 1.1 s on an M-series Mac and 5 to 8 s on the server it runs on, so a step that changed nothing cost four to five minutes of CPU, and the mailbox never finished a pass between two pieces of new mail.

## What

- A connection keeps the whole hub it read last. `load_hub` and `load` under `All` answer from it while the database has not changed for that connection: `PRAGMA data_version` moves when any other connection commits, the connection's own change count when it writes a row. A read inside a transaction is never kept, as a rollback would leave it standing.
- A debug build reads again on every reuse and compares, so the tests of every consumer check the rule.
- `PimdirStore::load_hub_shared` hands out the kept hub without copying it; `load_hub` copies as before.
- `PimdirReader::hub_reads` counts the whole-hub reads the database answered and those the kept hub answered, for a consumer to log.

## Out

- A scoped read (`Links`, `Handles`): it is small.
- Sharing the kept hub between connections: each keeps its own, and a write through one is read again by the other.
