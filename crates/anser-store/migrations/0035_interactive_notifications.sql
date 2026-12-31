ALTER TABLE interactions ADD COLUMN cancelled_at INTEGER;
ALTER TABLE interactions ADD COLUMN fingerprint BLOB;
ALTER TABLE interactions ADD COLUMN route_message_id TEXT;
ALTER TABLE interactions ADD COLUMN task_id TEXT;
ALTER TABLE interactions ADD COLUMN task_generation INTEGER;
ALTER TABLE agent_tasks ADD COLUMN generation INTEGER NOT NULL DEFAULT 0;
ALTER TABLE interactions ADD COLUMN guest_hash BLOB;
ALTER TABLE interactions ADD COLUMN guest_until INTEGER;
ALTER TABLE interactions ADD COLUMN guest_reply INTEGER NOT NULL DEFAULT 0;
CREATE INDEX interaction_history ON interactions(owner_key,inbox_id DESC);
CREATE INDEX interaction_task ON interactions(task_id) WHERE task_id IS NOT NULL;
ALTER TABLE agent_tasks ADD COLUMN question_id TEXT REFERENCES interactions(id) ON DELETE SET NULL;
CREATE TRIGGER task_question_cancel AFTER UPDATE OF status ON agent_tasks
WHEN NEW.status IN ('cancelled','completed','failed') AND OLD.question_id IS NOT NULL BEGIN
 UPDATE interactions SET cancelled_at=NEW.updated_at WHERE id=OLD.question_id AND reply IS NULL AND cancelled_at IS NULL AND expires_at>NEW.updated_at;
END;
CREATE TRIGGER question_changed AFTER UPDATE OF reply,cancelled_at ON interactions BEGIN
 INSERT INTO inbox_changes(user_id,client_id,inbox_id) SELECT user_id,client_id,id FROM inbox WHERE id=NEW.inbox_id;
 UPDATE agent_tasks SET question_id=NULL,updated_at=coalesce(NEW.replied_at,NEW.cancelled_at),
 lease_until=CASE WHEN status='running' THEN coalesce(NEW.replied_at,NEW.cancelled_at)+300000 END
 WHERE id=NEW.task_id AND question_id=NEW.id;
END;
