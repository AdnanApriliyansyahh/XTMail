-- Uji A/B subjek (KP-13). Kosong berarti tidak diuji.
ALTER TABLE campaigns ADD COLUMN subject_b TEXT NOT NULL DEFAULT '';
-- Follow-up otomatis (OT-1). Emailnya adalah kampanye anak dengan isi sendiri, supaya
-- antrean, batas harian, dan pemeriksaannya sama. 0 hari berarti tidak dipakai.
ALTER TABLE campaigns ADD COLUMN follow_days INTEGER NOT NULL DEFAULT 0;
ALTER TABLE campaigns ADD COLUMN parent_id INTEGER REFERENCES campaigns (id) ON DELETE CASCADE;
CREATE UNIQUE INDEX campaigns_parent ON campaigns (parent_id);
ALTER TABLE campaign_recipients ADD COLUMN variant TEXT NOT NULL DEFAULT 'a'
    CHECK (variant IN ('a', 'b'));

-- Rancangan editor blok (KP-12) dalam JSON. html tetap berisi hasil jadinya.
ALTER TABLE outbox ADD COLUMN blocks TEXT NOT NULL DEFAULT '';
ALTER TABLE templates ADD COLUMN blocks TEXT NOT NULL DEFAULT '';
