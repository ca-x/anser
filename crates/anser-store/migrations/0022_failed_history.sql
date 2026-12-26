-- Keep failure triage in history order, without indexing successful deliveries.
CREATE INDEX messages_failed_history ON messages(created_at DESC, id DESC)
    WHERE history_deleted=0 AND status IN ('failed','dead');

-- A user's history may span many session keys. SQLite otherwise walks all
-- deliveries for those keys, even when only a handful have failed.
CREATE INDEX messages_failed_key_history ON messages(key_id, created_at DESC, id DESC)
    WHERE history_deleted=0 AND status IN ('failed','dead');
