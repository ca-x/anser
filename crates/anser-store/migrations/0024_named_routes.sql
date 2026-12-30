-- Independent of per-message routes, which are immutable delivery snapshots.
CREATE TABLE named_routes (
    name TEXT PRIMARY KEY NOT NULL,
    policy TEXT NOT NULL CHECK (json_valid(policy))
) WITHOUT ROWID;
