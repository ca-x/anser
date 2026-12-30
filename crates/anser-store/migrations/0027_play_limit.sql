-- NULL is unlimited. A completion and the last-play deletion are one statement.
ALTER TABLE notification_audio ADD COLUMN plays_left INTEGER CHECK (plays_left BETWEEN 0 AND 65535);
CREATE TRIGGER notification_audio_exhausted AFTER UPDATE OF plays_left ON notification_audio
WHEN NEW.plays_left = 0 BEGIN
    DELETE FROM notification_audio WHERE message_id = NEW.message_id;
END;
