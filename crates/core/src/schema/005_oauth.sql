-- Akun google dan microsoft memakai token, dan kolom password-nya kosong.
ALTER TABLE accounts ADD COLUMN auth TEXT NOT NULL DEFAULT 'password'
    CHECK (auth IN ('password', 'google', 'microsoft'));
ALTER TABLE accounts ADD COLUMN refresh_token TEXT;
ALTER TABLE accounts ADD COLUMN access_token TEXT;
ALTER TABLE accounts ADD COLUMN token_expires INTEGER;
