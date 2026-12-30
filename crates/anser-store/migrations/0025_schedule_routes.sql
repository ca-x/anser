ALTER TABLE scheduled_tasks ADD COLUMN route TEXT REFERENCES named_routes(name)
    CHECK (route IS NULL OR topic_id IS NULL);
CREATE INDEX scheduled_tasks_route ON scheduled_tasks(route) WHERE route IS NOT NULL;

DROP VIEW scheduled_task_views;
CREATE VIEW scheduled_task_views AS
SELECT s.id,s.name,s.plugin_id,t.name AS topic,s.route,
       CASE WHEN s.rule IS NULL OR json_extract(s.rule, '$.kind')='interval' THEN s.interval_minutes END AS interval_minutes,
       coalesce(s.rule,json_object('kind','interval','minutes',s.interval_minutes)) AS rule,
       s.enabled,s.completed,CASE WHEN s.completed=0 THEN s.next_at END AS next_at,
       s.last_at,s.last_status,s.last_count
FROM scheduled_tasks s LEFT JOIN topics t ON t.id=s.topic_id;
