-- Whether the install gets desktop entries and icons. NULL keeps soar's
-- default for the package.
ALTER TABLE packages ADD COLUMN desktop_integration BOOLEAN;
