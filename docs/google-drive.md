# Google Drive

Hed can keep a copy of your notes and transcripts in your own Google Drive. In Settings, press
**Connect Google Drive** and sign in with your browser.

## What goes where

- Hed talks to Google directly from your computer. There is no Hed server.
- It uploads the notes and the transcript as a Google Doc. **Audio is never uploaded.**
- Files go in a `Hed` folder, with a folder inside it for each recurring meeting.
- Hed asks for the `drive.file` permission only: it can see and change the files it made, and
  nothing else in your Drive.
- Your computer always has the full copy. Clear **Save to Google Drive** on a meeting to stop
  updating its document. Deleting a meeting in Hed leaves the document in Drive.
- If you edit a document in Drive, a later change to that meeting in Hed replaces your edit.
- The sign-in is stored in `google.json` in Hed's settings folder, readable only by your user
  account. **Disconnect** deletes it and cancels the access at Google. You can also cancel it at
  [myaccount.google.com/connections](https://myaccount.google.com/connections).

## Create a Google Cloud client

Google needs to know which app is asking. A copy of Hed built without a client shows
"This copy of Hed has no Google sign-in built in". Everything else works without one. You can create a client yourself, for free:

1. Create a project at [console.cloud.google.com](https://console.cloud.google.com/projectcreate).
2. Turn on the [Google Drive API](https://console.cloud.google.com/apis/library/drive.googleapis.com).
3. Open [Google Auth Platform](https://console.cloud.google.com/auth/overview) and press
   **Get started**. Enter the app name and your email, and choose **External**.
4. Under [Data Access](https://console.cloud.google.com/auth/scopes), add the scope
   `https://www.googleapis.com/auth/drive.file`.
5. Under [Audience](https://console.cloud.google.com/auth/audience), add your own Google address
   as a test user.
6. Under [Clients](https://console.cloud.google.com/auth/clients), press **Create client** and
   choose **Desktop app**. Copy the client ID and the client secret right away: Google shows the
   full secret only once.
7. In Hed, open Settings > Google Drive > **Use your own Google Cloud client**, paste both, and
   press **Connect Google Drive**.

While the app's status is **Testing**, only its test users can sign in, and Google ends each
sign-in after 7 days. **Publish app** on the Audience page removes both limits. Google may ask
for a home page and a privacy policy first. `drive.file` is a non-sensitive scope, so Google's
[full verification isn't mandatory](https://support.google.com/cloud/answer/13463073); showing the
app's name and logo on the sign-in page needs its lighter brand verification.

## Build the client into Hed

Set these when building, and everyone who uses that build can connect without the steps above:

```sh
HED_GOOGLE_CLIENT_ID=… HED_GOOGLE_CLIENT_SECRET=… cargo build --release
```

The GitHub build reads them from repository secrets with the same names. Don't commit them. Anyone
can extract them from a downloaded app, as with every desktop app; they identify Hed and give no
access to anyone's Drive.
