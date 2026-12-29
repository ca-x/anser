-- A pending message can have many routes. Read its aggregate status without
-- scanning completed history or joining the queue, even for scoped histories.
CREATE INDEX messages_pending_history ON messages(created_at DESC, id DESC)
    WHERE history_deleted=0 AND status='pending';
CREATE INDEX messages_pending_key_history ON messages(key_id, created_at DESC, id DESC)
    WHERE history_deleted=0 AND status='pending';
