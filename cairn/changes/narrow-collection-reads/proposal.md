---
cairn: change
id: narrow-collection-reads
status: landed
created: 2026-12-01
---

# Read collection state and reconciliation evidence directly

A sync can need a checkpoint, a binding count or a handful of conflicting
items even when the collection holds tens of thousands of messages. Give each
of these reads a narrow store path and seek summaries and addresses by link
on a scoped load. Preserve the canonical SQL and database format.
