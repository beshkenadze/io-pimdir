---
cairn: delta
change: narrow-collection-reads
---

## ADDED Requirements

The owner SHALL offer a state-only read of checkpoint, coverage and round,
and sparse reads of committed reconciliation evidence. Acknowledged binding
counts SHALL include still-bound tombstones and legacy base witnesses and
exclude retained items. The whole-hub read counter is per connection.

## MODIFIED Requirements

An empty handle or link scope SHALL omit hub and supersession queries. Scoped
summary and address reads SHALL constrain the key by collection and link.

## REMOVED Requirements
