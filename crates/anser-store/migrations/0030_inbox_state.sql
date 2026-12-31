ALTER TABLE inbox ADD COLUMN starred INTEGER NOT NULL DEFAULT 0;
ALTER TABLE inbox ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE inbox ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;

-- Body-free bounded journal. New messages still use the original delivery cursor.
CREATE TABLE inbox_changes (
    revision INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL,
    client_id TEXT,
    inbox_id INTEGER NOT NULL
) STRICT;
CREATE INDEX inbox_changes_owner ON inbox_changes(user_id,revision);
CREATE TRIGGER inbox_state_changed AFTER UPDATE OF read_at,starred,pinned,archived ON inbox
WHEN OLD.read_at IS NOT NEW.read_at OR OLD.starred != NEW.starred
  OR OLD.pinned != NEW.pinned OR OLD.archived != NEW.archived
BEGIN
    INSERT INTO inbox_changes(user_id,client_id,inbox_id) VALUES(NEW.user_id,NEW.client_id,NEW.id);
END;
CREATE TRIGGER inbox_removed AFTER DELETE ON inbox BEGIN
    INSERT INTO inbox_changes(user_id,client_id,inbox_id) VALUES(OLD.user_id,OLD.client_id,OLD.id);
END;
CREATE TRIGGER inbox_changes_trim AFTER INSERT ON inbox_changes BEGIN
    DELETE FROM inbox_changes WHERE revision <= NEW.revision - 10000;
END;

-- External content avoids a second copy of bodies. Inbox text is immutable.
CREATE VIRTUAL TABLE inbox_fts USING fts5(title,body,topic,from_username,
    content='inbox', content_rowid='id', tokenize='trigram');
INSERT INTO inbox_fts(inbox_fts) VALUES('rebuild');
CREATE TRIGGER inbox_index AFTER INSERT ON inbox BEGIN
    INSERT INTO inbox_fts(rowid,title,body,topic,from_username)
    VALUES(NEW.id,NEW.title,NEW.body,NEW.topic,NEW.from_username);
END;
CREATE TRIGGER inbox_unindex AFTER DELETE ON inbox BEGIN
    INSERT INTO inbox_fts(inbox_fts,rowid,title,body,topic,from_username)
    VALUES('delete',OLD.id,OLD.title,OLD.body,OLD.topic,OLD.from_username);
END;
