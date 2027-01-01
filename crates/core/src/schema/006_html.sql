-- text: isi di body. rich: html dari editor. code: html yang ditulis pengguna apa adanya.
-- Untuk rich dan code, body adalah versi teks yang dibuat dari html.
ALTER TABLE outbox ADD COLUMN format TEXT NOT NULL DEFAULT 'text'
    CHECK (format IN ('text', 'rich', 'code'));
ALTER TABLE outbox ADD COLUMN html TEXT NOT NULL DEFAULT '';
-- Terisi jika file ini gambar di dalam isi, dirujuk html sebagai cid:<content_id>.
ALTER TABLE outbox_attachments ADD COLUMN content_id TEXT;
