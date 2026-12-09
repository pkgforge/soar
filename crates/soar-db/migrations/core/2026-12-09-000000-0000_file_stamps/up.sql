-- The files a package runs from, as soar left them, so a change made by
-- anything else can be noticed.
ALTER TABLE packages ADD COLUMN file_stamps JSONB;
