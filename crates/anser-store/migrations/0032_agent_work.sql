ALTER TABLE agent_tasks ADD COLUMN priority INTEGER NOT NULL DEFAULT 0 CHECK(priority BETWEEN 0 AND 2);
ALTER TABLE agent_tasks ADD COLUMN due_at INTEGER;
ALTER TABLE agent_tasks ADD COLUMN progress INTEGER NOT NULL DEFAULT 0 CHECK(progress BETWEEN 0 AND 100);
DROP INDEX agent_inbox;
CREATE INDEX agent_inbox ON agent_tasks(agent_id,priority,created_at,id) WHERE status IN ('pending','running');
