-- Optional missing-file audit fixture: inserts attachment id=99 with NO file on disk
INSERT INTO attachments (id, container_id, container_type, filename, disk_filename, filesize, content_type, digest, downloads, author_id, description, file)
VALUES (99, 1240, 'WorkPackage', 'missing-file.png', 'missing-file.png', 1024, 'image/png', 'missing_md5', 0, 2, 'Intentional missing CarrierWave file for dry-run audit', 'missing-file.png')
ON CONFLICT (id) DO NOTHING;

SELECT setval(pg_get_serial_sequence('attachments', 'id'), GREATEST((SELECT MAX(id) FROM attachments), 99), TRUE);
