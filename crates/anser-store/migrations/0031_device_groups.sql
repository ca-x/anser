CREATE TABLE device_groups (
    id TEXT PRIMARY KEY CHECK(id LIKE 'group:%'),
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE TABLE device_group_members (
    group_id TEXT NOT NULL REFERENCES device_groups(id) ON DELETE CASCADE,
    client_id TEXT NOT NULL REFERENCES api_keys(id) ON DELETE CASCADE,
    PRIMARY KEY(group_id, client_id)
) STRICT;
CREATE INDEX device_group_client ON device_group_members(client_id);
CREATE VIEW inbox_device_selectors AS
    SELECT id AS selector,id AS client_id,expires_at FROM paired_inbox_targets
    UNION ALL
    SELECT m.group_id,t.id,t.expires_at FROM device_group_members m
        JOIN paired_inbox_targets t ON t.id=m.client_id;
