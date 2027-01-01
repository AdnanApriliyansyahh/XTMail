-- Draf dari server bisa punya Bcc. Tanpa kolom ini penerimanya hilang saat draf dilanjutkan.
ALTER TABLE messages ADD COLUMN bcc_list TEXT NOT NULL DEFAULT '[]';
-- Draf yang sudah tersimpan dibaca ulang dari server, kecuali yang sedang dilanjutkan di sini
-- atau masih punya perubahan yang belum terkirim.
UPDATE folders SET uid_validity = NULL WHERE role = 'drafts'
    AND NOT EXISTS (SELECT 1 FROM pending_ops o WHERE o.folder_id = folders.id)
    AND NOT EXISTS (SELECT 1 FROM outbox o JOIN messages m ON m.id = o.source_draft
        WHERE m.folder_id = folders.id);
