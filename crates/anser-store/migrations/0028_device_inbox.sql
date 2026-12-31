-- Keep the original UNIQUE(user_id,message_id) for personal mail. Device
-- copies have their own receipt link and independent read/cursor state.
ALTER TABLE inbox ADD COLUMN client_id TEXT;
ALTER TABLE inbox ADD COLUMN client_message_id TEXT REFERENCES messages(id) ON DELETE SET NULL;
CREATE UNIQUE INDEX inbox_client_message ON inbox(client_id,client_message_id) WHERE client_id IS NOT NULL;
CREATE INDEX inbox_client_receipt ON inbox(client_message_id) WHERE client_message_id IS NOT NULL;
CREATE VIEW paired_inbox_targets AS
 SELECT k.id,k.user_id,k.expires_at FROM api_keys k JOIN users u ON u.id=k.user_id
 WHERE k.session=1 AND k.paired=1 AND k.enabled=1 AND u.enabled=1;
