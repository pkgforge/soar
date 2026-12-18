-- Whether soar checks that the package is built for a machine this system
-- runs. FALSE when the install skipped the check, NULL otherwise.
ALTER TABLE packages ADD COLUMN arch_check BOOLEAN;
