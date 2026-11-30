---
cairn: log
change: a-whole-hub-is-read-once-a-change
date: 2026-11-30
---
# A whole hub is read once a change of the database

`load_hub` and `load` under `PimdirLoadScope::All` decoded the whole collection on every call. neverest's reconcile of one mail collection with nothing to change made 43 such calls; on a 77,412-item collection each costs 1.1 s on an M-series Mac and 5 to 8 s on the server, which made a quiet step four to five minutes of CPU.

A connection now keeps the whole hub it read last, with `PRAGMA data_version` and its own change count at that moment, and answers from it while both stand. A read inside a transaction is never kept. A debug build reads again on every reuse and compares, treating a commit that raced the two reads as a change. `load_hub_shared` returns the kept hub without a copy; `hub_reads` counts both kinds of read.

Measured on a copy of that store: a whole-hub read 1.1 to 1.3 s, a reuse with the copy 0.14 s, a `load` under `All` over the kept hub 0.11 s. On neverest's model mailbox a pass with nothing to change went from 269 whole-hub reads to 63.

Tests: `hub_memo_tests` (four); removing the `data_version` term, the change-count term or the transaction bypass each turns one of them red. Capability moved: store.
