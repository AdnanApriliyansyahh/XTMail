# XTMail

[Bahasa Indonesia](README.md) | **English**

A desktop email app for Windows that brings all your email accounts, contact lists, and email marketing campaigns into one place. Everything runs on your own computer, with no hosting, VPS, or cloud subscription.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/gambar/en/email-gelap.png">
  <img alt="XTMail inbox with three accounts in one list" src="docs/gambar/en/email.png">
</picture>

**[Download XTMail 0.2.0 for Windows](https://github.com/AdnanApriliyansyahh/XTMail/releases/download/v0.2.0/XTMail_0.2.0_x64-setup.exe)** (7.3 MB), then follow [Getting started](#getting-started).

[![Support me on Saweria](https://img.shields.io/badge/Support_me_on_Saweria-faae2b?style=for-the-badge)](https://saweria.co/XTrovert)

XTMail is made by **XTrovert Dev** for marketing and sales staff, for example in hotels, who reply to clients from several accounts, manage client lists, and send offers every day. The app is free and available in English and Indonesian, following your Windows display language. You can switch in **Settings > Appearance**.

> **Status:** version 0.2.0, still in development. The features below work and have been tested with a mock mail server. Google and Outlook login and campaign sending have not been tested with the real providers yet.

## Table of contents

**For users:** [Problems it solves](#problems-it-solves) · [Highlights](#highlights) · [Screenshots](#screenshots) · [Features](#features) · [Getting started](#getting-started) · [How campaign sending works](#how-campaign-sending-works) · [Keyboard shortcuts](#keyboard-shortcuts) · [Security and privacy](#security-and-privacy) · [Limitations](#limitations) · [Troubleshooting](#troubleshooting) · [Support development](#support-development)

**For developers:** [Running from source](#running-from-source) · [Technology](#technology) · [Developer guide](#developer-guide) · [What's next](#whats-next) · [Documentation](#documentation)

## Problems it solves

- Work email is spread over several accounts that have to be opened one by one.
- Client lists live in separate Excel files, with no communication history.
- Bulk mail sent with BCC cannot be tracked, has no unsubscribe option, and can get an account blocked.

## Highlights

- **Your data stays on your computer.** Email, contacts, and campaigns are stored in an encrypted database. Its key is kept in Windows Credential Manager.
- **No extra server needed.** Unsubscribe requests, replies, and bounced mail are read directly from your inbox.
- **No silent double sending.** The queue is saved before the first email goes out. If the app stops or the connection drops while sending, recipients whose status is unclear are not emailed again until you decide.
- **Respects recipients.** Every campaign email has an unsubscribe link that cannot be turned off. Contacts who unsubscribe receive no campaigns from any account, and importing them again does not reactivate them.
- **Protects your sender reputation.** There is a daily limit, a random delay between emails, SPF/DKIM/DMARC checks, and an automatic stop when too many emails bounce.
- **Safe reading.** Scripts are removed, remote tracking images are blocked until you allow them, and full link addresses are shown before they open.
- **Honest report numbers.** Reports use the same data as the recipient log. Things that cannot be measured, such as clicks, are not made up.
- **English and Indonesian interface**, with light and dark modes you can switch from the top bar, and keyboard shortcuts.

### Compared with bulk mail over BCC

| | Ordinary BCC | XTMail |
|---|---|---|
| Other recipients' addresses | Hidden, but easily exposed by using the wrong field | Each recipient gets their own email |
| Greeting by name | Not possible | Possible, with a fallback when the data is empty |
| Unsubscribing | Recorded by hand | Recognised from the inbox and applied to all accounts |
| Bounced email | Searched for one by one in the inbox | The contact is marked automatically |
| Provider sending limits | Easy to exceed | Guarded by a daily limit and delays |
| Sending results | Not visible | A status for each recipient, and a report |

## Screenshots

Every screen has a light and a dark mode. Switch with the button in the top bar.

| Contacts | Campaign list |
|---|---|
| ![Contacts](docs/gambar/en/kontak.png) | ![Campaign list](docs/gambar/en/kampanye.png) |
| Lists, tags, and status for each client, with history beside the table | Status, progress, and replies for each campaign |

| Building a campaign | Campaign progress |
|---|---|
| ![Building a campaign](docs/gambar/en/kampanye-isi.png) | ![Campaign progress](docs/gambar/en/kampanye-progres.png) |
| Four steps, with pre-send checks on the right | The status of each recipient while a campaign runs |

| Reports | Settings |
|---|---|
| ![Reports](docs/gambar/en/laporan-gelap.png) | ![Settings](docs/gambar/en/pengaturan-gelap.png) |
| Sent emails, replies, bounces, and unsubscribes | Language, notifications, and the donation button, on the same page as accounts and backup |

Names, addresses, and companies in all screenshots are sample data.

## Features

### Daily email

- Multiple accounts: Gmail, Outlook, Yahoo, and your own IMAP/SMTP server
- A unified inbox with a colour and short name for each account
- Select many emails at once to mark, archive, move, or delete them
- Other server folders and labels are shown, searchable, and available as move targets. Create a new folder from the **Other folders** menu
- Archive to tidy the inbox without deleting email
- Undo a delete or move straight from the message at the bottom of the screen
- Address suggestions while writing, from your contacts and from people you have exchanged email with
- Two-way sync: read status, stars, moves, and deletions
- Conversation view, filters, and offline search
- Formatted editor, HTML code mode with preview, or plain text
- Canned replies for text you send often
- Automatically saved drafts, undo send, and a signature for each account
- Scheduled sending: in 1 hour, tomorrow morning, Monday morning, or a time you choose
- Reminders when a sent email has no reply after 1, 3, 7, or 14 days
- Save a sender to your contacts directly from an email
- Attachments up to 18 MB per email, with a warning for files that can run programs
- An outbox that shows why an email failed to send
- Synced email stays readable offline
- Windows notifications, and the app keeps running in the system tray

### Contacts

- Lists, tags, status, notes, and the source of each contact's consent
- Excel/CSV import with column matching, a preview, and a reason for every rejected row
- Imports of up to 200,000 rows or 50 MB per file
- Each address is stored only once
- Tag, add to a list, or delete many contacts at once
- Saved segments that combine lists, tags, status, and last contact date, which can be used as campaign recipients
- Contact clean-up: find mistyped domains or domains that do not accept email, and merge duplicate contacts
- Export filtered results to Excel or CSV
- Email and campaign history for each contact

### Campaigns

- Four steps: Recipients, Email Content, Delivery, Review
- Content that adapts to the recipient, for example `{{name|there}}`
- Drag-and-drop block editor: headings, text, images, buttons, dividers, and spacing. A formatted editor, HTML code, and plain text are available too
- Templates, attachments, previews, and test emails
- A spam risk estimate and warnings about mistyped addresses before sending
- Two-subject (A/B) tests, compared by replies
- Automatic follow-ups after 1 to 30 days, only to people who have not replied
- Schedule, daily limit, delay between emails, and estimated finish time
- Pause, continue, or cancel at any time
- Delivery status for each recipient, which can be exported

### Reports

- Number of sent emails, bounces, replies, and unsubscribes
- Comparison between campaigns by period, which can be exported

### Backup

- Once a day, while the app is open, contacts, campaigns, templates, canned replies, drafts, and email are copied to a folder you choose. The last seven backups are kept.
- Backup files are locked with a recovery password. Email account passwords are not included.
- Each backup is read back after it is made. A warning appears after more than 7 days without a new backup.
- You can restore on another computer, or when the data on this computer is damaged.

## Getting started

### Install the app

1. Download [`XTMail_0.2.0_x64-setup.exe`](release/XTMail_0.2.0_x64-setup.exe) from the `release` folder.
2. Run the file. XTMail is installed for the current Windows user, without administrator rights.
3. If a SmartScreen warning appears, click **More info**, then **Run anyway**. The warning appears because the installer is not signed yet.

To make sure the file has not been changed, run `Get-FileHash` in PowerShell and compare the result:

```powershell
Get-FileHash .\XTMail_0.2.0_x64-setup.exe
```

```
65CE1FAD628D6DC61CA45EF59762879155DD986564FA3A723568FA2391E96A9A
```

### Update or uninstall

- **Update:** quit XTMail from its icon near the clock, then run the new installer. Your accounts, email, and contacts are kept.
- **Uninstall:** use **Windows Settings > Apps**. Your data is kept, so your accounts appear again if you reinstall XTMail.
- **Uninstall and delete your data:** tick **Delete the application data** while uninstalling. This cannot be undone, so make a backup first.

### 1. Connect an email account

Open the app and choose your provider.

| Provider | How to log in |
|---|---|
| Gmail | Browser login, or an app password if no Client ID has been set |
| Outlook | Browser login. Requires a Client ID |
| Yahoo | An app password from Yahoo Account Security |
| Other email | Address, password, and IMAP and SMTP servers. The app tries both before saving |

To **remove an account**, open **Settings** (`Ctrl+,`) and choose **Delete** in the email accounts section, or click **All accounts** at the top left of the Email screen and then the `⋯` button next to the account. Its email, drafts, and login data are deleted from this computer. Email on the server, contacts, and campaign reports are kept. Draft campaigns from that account move to another account, or are deleted if there is no other account. An account used by a scheduled, running, or paused campaign can only be removed after that campaign finishes or is cancelled.

### 2. Add contacts

Open **Contacts**, then choose **Import Excel/CSV**. Example file:

| Name | Email | Company | Phone | Tag |
|---|---|---|---|---|
| Budi Santoso | budi@contoh.id | Example Ltd | 0411000000 | Meeting |

Your headings may be different, in English or Indonesian: the app guesses them, and you can change the match before importing. Only the email column is required.

### 3. Send your first campaign

1. Open **Campaigns**, then choose **New Campaign**.
2. Choose recipients from all contacts, or from certain lists and tags.
3. Write the subject and content. Use the **Name** or **Company** button to insert recipient data.
4. Set the sender account, daily limit, delay, and schedule.
5. Check the result in **Review**, send a test email to your own account, then start.

Start with a small number, especially from an account or domain that has never sent bulk mail.

### 4. Set up backups

1. Open **Settings > Backup**, then click **Set up backup**.
2. Choose a folder. A USB drive, another drive, or a synced folder such as OneDrive is best, so the backup survives if the laptop breaks or is lost.
3. Create a recovery password and write it down somewhere other than this computer. If you forget it, nobody can open the backup.

To restore, click **Restore from backup…** on the first screen or in Settings, then choose the `.xtbackup` file. After that:

- Email accounts need to log in again, except accounts that are still connected on the same computer.
- Unfinished campaigns are paused. Email sent after the backup was made is not recorded, so check your Sent folder before continuing them.
- The data from before the restore is not deleted. Its file is named `mail sebelum dipulihkan …` in the app's data folder.

### Recipient data you can insert

| Text | Result |
|---|---|
| `{{name}}` | Contact name |
| `{{company}}` | Company name |
| `{{title}}` | Job title |
| `{{phone}}` | Phone number |
| `{{email}}` | Email address |
| `{{name\|there}}` | Contact name, or "there" when empty |

The Indonesian names `{{nama}}`, `{{perusahaan}}`, `{{jabatan}}`, and `{{telepon}}` work in both languages too.

## How campaign sending works

1. The full queue is saved before the first email is sent.
2. The contact's status is checked again right before each email is sent.
3. The "sending" status is saved before the server is contacted, so an app crash can be recognised.
4. Temporary failures are retried after 5 minutes, 30 minutes, and then 2 hours.
5. Replies, bounces, and unsubscribe requests are read from the sender account's inbox.

A campaign stops by itself when:

- more than 5% of emails bounce, after at least 50 emails
- 5 emails in a row fail
- the provider refuses because of a sending limit
- the sender account's login is rejected

Sending also waits if the sender's inbox has not synced in the last 15 minutes, because new unsubscribe requests may not have been read yet.

The daily limit counts the last 24 hours and combines all campaigns and ordinary email from that account.

| Recipient status | Meaning |
|---|---|
| Queued | Not sent yet |
| Sent | Accepted by the sending server |
| Bounce | The address was rejected. The contact receives no more campaigns |
| Failed | Not sent for another reason, shown in the Activity column |
| Skipped | The contact unsubscribed before their turn, or the campaign was cancelled |
| Uncertain | Interrupted while sending. You choose to send again or treat it as sent |

## Keyboard shortcuts

| Key | Action |
|---|---|
| `Ctrl+K` or `/` | Search the open screen |
| `N` | Write an email, add a contact, or create a campaign, depending on the screen |
| `R` / `A` / `F` | Reply / reply all / forward |
| `S` / `U` | Star / mark as unread |
| `E` / `V` | Archive / move to another folder |
| `Delete` | Delete email |
| `X` | Select the highlighted email. `Shift`+click selects a range, `Ctrl+A` selects all visible emails |
| `↑` `↓` or `K` `J` | Move through the email list |
| `Ctrl+Enter` | Send the email you are writing |
| `Ctrl+B` / `Ctrl+I` / `Ctrl+U` | Bold / italic / underline |
| `Ctrl+K` in the editor | Insert a link |
| `Esc` | Close the compose window or contact details, or clear the email selection |
| `F5` | Check for new email |
| `Ctrl+,` | Settings |
| `Ctrl+L` | Lock the app, if a PIN has been set |

## Security and privacy

- **Storage:** data is kept in `%LOCALAPPDATA%\com.rustmymail.desktop\mail.db` and is encrypted. The file cannot be opened without the key in Windows Credential Manager on the same computer.
- **Passwords:** Google and Outlook login happens in the browser, so those passwords never pass through the app. Passwords for other accounts are stored in the encrypted database.
- **Backup:** encrypted with a recovery password that the app does not store. Account passwords and tokens are not included.
- **PIN lock:** set it in **Settings > Security**. The app asks for the PIN when it opens and after the computer has been left idle, while email is still received and sent. The PIN hides the screen from other people and does not replace your Windows password. Keep the recovery code somewhere other than this computer.
- **Connections:** use TLS, and invalid certificates are rejected. Unencrypted connections can only be chosen after a warning.
- **Email content:** cleaned first, then shown in a separate area that cannot run scripts.
- **No tracking:** the app does not send your data to its developer. It only connects to email servers, login services, and DNS for domain checks, and loads remote images if you allow them.

Send campaigns only to people who agreed to receive them. The **Consent source** field is there to record where that consent came from.

## Limitations

- Campaigns are only sent while the computer is on and the app is open, including in the system tray. After an interruption, sending continues by itself.
- Unsubscribing works by email, not with one click. For that reason, XTMail is not suitable for sending more than 5,000 emails a day to Gmail.
- Clicks and opens are not counted. A/B tests are judged by replies, so they need enough recipients before there is a winner.
- The spam risk is only an estimate based on the email content. Address checks cannot confirm that a mailbox really exists.
- Backups only run while the app is open, including in the system tray. Downloaded attachments are not included, but can be downloaded again from the server.
- Scheduled email and reminders only work while XTMail is open, including in the tray. If the time has passed, the email is sent when the app is opened again.
- Server folders can be created from XTMail, but not renamed or deleted yet. Use webmail for that.
- Windows only. The installer is not signed yet, so Windows may show a warning.

## Troubleshooting

| Problem | What you can do |
|---|---|
| Gmail or Yahoo password is rejected | Use an app password, not your normal password. Two-step verification must be on |
| Outlook cannot be used | The Microsoft Client ID has not been set. See the [login registration guide](docs/pendaftaran-login.md) (in Indonesian) |
| An account is marked as needing a new login | Click the mark, then log in again |
| A campaign will not start because the inbox is not synced | Press `F5` on the Email screen, then try again once the account is connected |
| Campaign email lands in spam | Complete SPF, DKIM, and DMARC for your domain, use smaller attachments, and lower the daily limit |
| Forgotten PIN | Type the recovery code in the PIN field. The old PIN is removed, then set a new one |
| The database cannot be opened | Click **Restore from backup…** on the same screen. The old file is not deleted |
| The backup folder cannot be found | Reconnect the drive, or choose another folder in Settings > Backup |
| A folder just created in webmail is not visible | Press `F5` on the Email screen |
| Notifications do not appear | Check Windows Settings > System > Notifications, and Do Not Disturb mode |
| Old accounts appear after reinstalling | Uninstalling keeps your data. See [Update or uninstall](#update-or-uninstall) |
| The window disappears after closing it | The app is still running near the clock. Right-click its icon and choose Exit to close it completely |
| The app only shows a blank screen during development | Run `npm run dev`, not `tauri dev` |

## Running from source

### Requirements

- Windows 10 or 11 with WebView2
- [Rust](https://rustup.rs) and the MSVC Build Tools
- [Node.js](https://nodejs.org)
- [Strawberry Perl](https://strawberryperl.com) and [NASM](https://www.nasm.us), to compile OpenSSL

Run these commands from PowerShell, not Git Bash. The first build takes a while because it compiles OpenSSL.

| Command | Purpose |
|---|---|
| `npm install` | Installs the required tools |
| `npm run dev` | Runs the app |
| `npm test` | Checks that every text is translated, then runs the core tests |
| `npm run build` | Builds the installer in `target/release/bundle/nsis` |

In short:

```powershell
git clone https://github.com/AdnanApriliyansyahh/XTMail.git
cd XTMail
npm install
npm run dev
```

### Google and Outlook login

Browser login needs your own Client ID. Follow the [login registration guide](docs/pendaftaran-login.md) (in Indonesian). Without a Client ID, Gmail still works with an app password, but Outlook cannot be used yet.

## Technology

| Part | Technology |
|---|---|
| Desktop app | Tauri 2 and WebView2 |
| Core logic | Rust |
| Database | Encrypted SQLite (SQLCipher) with FTS5 search |
| Interface | HTML, CSS, and JavaScript without a framework |

```
crates/core   Core logic: accounts, sync, sending, contacts, campaigns
src-tauri     Link between the interface and the core, notifications, system tray
ui            App interface
docs          Design guide and login registration
release       Ready-to-use Windows installer
```

The interface never talks directly to email servers, the database, or passwords. Everything goes through the Rust core.

```
Interface (WebView2)
      |  Tauri commands and events
Rust core: accounts, sync, sending, contacts, campaigns
      |                      |
Encrypted SQLite       IMAP / SMTP / browser login
```

## Developer guide

### Trying it without a real account

Run the mock mail server in one terminal, then the app in another:

```powershell
node crates/core/tests/common/mail-server.mjs --manual
```

Add an account through **Other email** with these values:

| Field | Value |
|---|---|
| Address | `sales@hotelcontoh.id` |
| Password | `sandi-uji` |
| IMAP server | `127.0.0.1`, port `14301`, no encryption |
| SMTP server | `127.0.0.1`, port `14250`, no encryption |

This account goes into the same database as your own accounts. To keep them apart, create a file named `uji.json` containing `{"identifier":"com.rustmymail.test"}`, then run:

```powershell
npm run dev -- --config uji.json
```

### Checks before submitting changes

```powershell
npm test
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

### Adding or changing text

Indonesian is the source language, and the Indonesian text is also the key for its translation.

- **Interface:** write `tr("Simpan")` or ``tr`${n} detik` ``, then add the English text to `ui/js/en.js`.
- **Rust:** write `t!("Isi subjek email.")`, then add the English text to `crates/core/src/en.rs`.

`npm test` fails if a translation is missing or no longer used.

## What's next

- [ ] Testing with real Gmail, Outlook, and Yahoo accounts
- [ ] Google and Microsoft verification, and a signed installer

## Documentation

These documents are in Indonesian.

- [PRD.md](PRD.md): product requirements and decisions made so far
- [docs/desain.md](docs/desain.md): interface design guide
- [docs/pendaftaran-login.md](docs/pendaftaran-login.md): how to register Google and Outlook login

## Support development

If XTMail helps your work, you can support its development on Saweria. Donations are voluntary and do not unlock extra features. The button is also at the bottom of **Settings**. Feedback and bug reports help a lot too.

[![Support me on Saweria](https://img.shields.io/badge/Support_me_on_Saweria-faae2b?style=for-the-badge)](https://saweria.co/XTrovert)
