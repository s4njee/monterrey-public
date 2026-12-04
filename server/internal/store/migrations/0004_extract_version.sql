-- Which version of the scanner's extraction produced a book's stored metadata.
-- Books from an older version are re-extracted on the next scan, so new derived
-- data (such as where contents entries fall inside a chapter file) reaches
-- books that haven't changed on disk.
ALTER TABLE books ADD COLUMN extract_version INTEGER NOT NULL DEFAULT 1;
