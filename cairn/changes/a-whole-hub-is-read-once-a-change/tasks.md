---
cairn: tasks
change: a-whole-hub-is-read-once-a-change
---
# Tasks

- [x] `whole_hub` in src/client/write.rs: the kept hub, its `data_version` and change count, never kept inside a transaction; the debug build compares every reuse with a read
- [x] `load` under `All` and `load_hub` read through it; `load_hub_shared`; `PimdirReader::hub_reads`
- [x] Unit tests in `hub_memo_tests`: read once while unchanged, read again after a row this connection writes, after a commit of another connection, and after a rolled-back transaction. Each of the three conditions removed turns one red
- [x] delta.md, fold into cairn/spec/store.md, log, CHANGELOG
- [ ] neverest pins the revision and logs the counts per collection step
