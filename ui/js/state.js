// Keadaan bersama antarbagian tampilan.
export const state = {
  view: "mail", // mail, contacts, campaigns, atau reports
  accounts: [],
  backup: null, // { folder, lastAt, lastSize, error, overdue, keep }
  providers: [], // penyedia yang punya login lewat browser
  counts: { inbox: {}, junk: 0, drafts: 0, waiting: 0, outbox: 0, failed: 0, folders: [] },
  account: null, // null berarti semua akun
  place: "inbox",
  folder: null, // folder server yang dibuka, hanya jika place = "folder"
  filter: "all",
  search: "",
  limit: 100,
  selecting: false, // kotak pilih terlihat di semua baris
  selected: new Map(), // id baris -> id semua email di percakapan itu
  open: null, // { ids, id } percakapan yang sedang dibaca
};

/** Nama singkat jika diisi pengguna, selain itu alamatnya. */
export const labelOf = (account) => account?.label || account?.email || "";
export const accountOf = (id) => state.accounts.find((a) => a.id === id);

/** Diisi app.js supaya bagian lain bisa meminta layar diperbarui tanpa saling mengimpor. */
export const actions = {};
