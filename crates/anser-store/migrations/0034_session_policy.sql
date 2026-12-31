CREATE TABLE session_policy (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    days INTEGER NOT NULL CHECK (days BETWEEN 1 AND 365)
) STRICT;
INSERT INTO session_policy(id, days) VALUES (1, 7);
