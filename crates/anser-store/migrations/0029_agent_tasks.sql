CREATE TABLE agent_tasks (
 id TEXT PRIMARY KEY NOT NULL,
 agent_id TEXT NOT NULL REFERENCES api_keys(id),
 batch_id TEXT NOT NULL, issuer TEXT NOT NULL,
 request_key TEXT,
 title TEXT NOT NULL, body TEXT NOT NULL,
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','running','completed','failed','cancelled')),
 lease TEXT, lease_until INTEGER,
 result TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
 UNIQUE(issuer,request_key,agent_id),
 CHECK((status='running')=(lease IS NOT NULL)),
 CHECK((status='running')=(lease_until IS NOT NULL))
) STRICT;
CREATE INDEX agent_inbox ON agent_tasks(agent_id,created_at,id) WHERE status IN ('pending','running');
CREATE INDEX agent_history ON agent_tasks(created_at,id);
CREATE INDEX task_batch ON agent_tasks(batch_id);
ALTER TABLE api_keys ADD COLUMN inbox_revision INTEGER NOT NULL DEFAULT 0;
CREATE TRIGGER task_added AFTER INSERT ON agent_tasks BEGIN
 UPDATE api_keys SET inbox_revision=inbox_revision+1 WHERE id=NEW.agent_id;
END;
CREATE TRIGGER task_changed AFTER UPDATE ON agent_tasks BEGIN
 UPDATE api_keys SET inbox_revision=inbox_revision+1 WHERE id=NEW.agent_id;
END;
CREATE INDEX agent_lease ON agent_tasks(agent_id,lease_until) WHERE lease_until IS NOT NULL;
