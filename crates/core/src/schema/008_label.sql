-- Nama singkat akun untuk panel kiri. Kosong berarti memakai alamat email.
ALTER TABLE accounts ADD COLUMN label TEXT NOT NULL DEFAULT '';
