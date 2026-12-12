-- What OpenCode 1.18 adds that the adapter does not read (synthetic).
ALTER TABLE session ADD COLUMN version text;
ALTER TABLE session ADD COLUMN agent text;
ALTER TABLE session ADD COLUMN cost real;
ALTER TABLE session ADD COLUMN tokens_input integer;
UPDATE session SET version = '1.18.3', agent = 'build', cost = 9.0, tokens_input = 999999;
CREATE TABLE session_message (
  id text PRIMARY KEY, session_id text NOT NULL, type text NOT NULL,
  time_created integer NOT NULL, time_updated integer NOT NULL, data text NOT NULL, seq integer
);
INSERT INTO session_message VALUES
  ('sm1', 'ses_root', 'agent-switched', 1780000000000, 1780000000000, '{"time":{"created":1780000000000},"agent":"build"}', 1),
  ('sm2', 'ses_root', 'model-switched', 1780000000000, 1780000000000, '{"time":{"created":1780000000000},"model":{"id":"model-a"}}', 2);
CREATE TABLE event (id text PRIMARY KEY, aggregate_id text, seq integer, type text, data text);
INSERT INTO event VALUES ('e1', 'ses_root', 1, 'message.updated.1', '{}');
INSERT INTO part VALUES
  ('n01', 'm2', 'ses_root', 1780000001000, 1780000001000, '{"type":"step-start","snapshot":"abc"}'),
  ('n02', 'm2', 'ses_root', 1780000001100, 1780000001100, '{"type":"reasoning","text":"synthetic","time":{"start":1780000001100}}'),
  ('n03', 'm2', 'ses_root', 1780000001200, 1780000001200, '{"type":"patch","hash":"abc","files":[]}'),
  ('n04', 'm2', 'ses_root', 1780000001300, 1780000001300, '{"type":"file","mime":"text/plain","filename":"a.txt","url":"data:,"}'),
  ('n05', 'm2', 'ses_root', 1780000001400, 1780000001400, '{"type":"agent","name":"explore"}');
