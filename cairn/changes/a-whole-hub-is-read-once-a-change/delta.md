---
cairn: delta
change: a-whole-hub-is-read-once-a-change
---
# Delta

## ADDED Requirements

### store: a whole hub is read once a change of the database
A connection SHALL keep the whole hub of the collection it read last and SHALL answer `load_hub`, `load_hub_shared` and `load` under `PimdirLoadScope::All` from it while the database has not changed for that connection: no other connection committed (`PRAGMA data_version` unchanged) and the connection changed no row (its change count unchanged). A whole hub read inside a transaction SHALL NOT be kept. The answer SHALL equal what a read of the database returns at that moment; a debug build SHALL check that on every reuse. `PimdirReader::hub_reads` SHALL count the reads the database answered and those the kept hub answered.

#### Scenario: Nothing changed between two reads
- GIVEN a connection that read a collection's whole hub
- WHEN it asks for it again, by `load_hub` or by `load` under `All`
- THEN the database is not read, and the answer is the same

#### Scenario: Another connection committed
- GIVEN two connections on one store, each holding the hub of a collection
- WHEN one writes an item
- THEN the next whole-hub read of either holds the item

#### Scenario: A transaction rolled back
- GIVEN a connection holding the hub of a collection
- WHEN it writes an item inside a transaction, reads the hub there and rolls back
- THEN the read inside the transaction holds the item and the next one does not

## MODIFIED Requirements

## REMOVED Requirements
