-- Presentation only. Authorization continues to use scopes. Legacy keys have
-- no creation source, so keep mixed and topic-restricted keys in API settings.
ALTER TABLE api_keys ADD COLUMN kind TEXT NOT NULL DEFAULT 'api'
    CHECK (kind IN ('api', 'mcp', 'agent'));
UPDATE api_keys SET kind = CASE json_extract(scopes, '$[0]')
    WHEN 'agent' THEN 'agent' ELSE 'mcp' END
WHERE session = 0 AND topic_prefix IS NULL AND json_array_length(scopes) = 1
    AND json_extract(scopes, '$[0]') IN ('interact', 'agent');
