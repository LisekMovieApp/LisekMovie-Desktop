# Signing releases

The app installs a new version on its own only when the author signed it. This
document is for the owner: making the keys, signing a release, changing keys, and
what to do when a key is lost.

## How it works

- Every release has `SHA256SUMS` (the hash of each package) and
  `SHA256SUMS.minisig` (its [minisign](https://jedisct1.github.io/minisign/) signature).
- The app downloads both, checks the signature with the public keys built into it,
  then checks the package against the signed sums, and only then installs.
- Two public keys are built in: the **main** key and the **spare** key. A signature by
  either is accepted. With one key only, losing it would cut every installed app off
  from updates for good.
- No signature, a wrong signature or changed sums: the app refuses and says why.
  Settings has "Allow updates without a signature", off by default. It lets unsigned
  releases through; a **wrong** signature is refused even then.
- The package names in `SHA256SUMS` contain the version, so an old signed file cannot be
  passed off as a newer release.

The private keys never go to this repository, to GitHub, or into a chat.
`.gitignore` skips key files, and the CI job "no private keys" (`scripts/check-secrets.sh`)
fails when one gets in anyway, also when a later commit removed it.

## 1. Make the keys (once)

Install minisign: Windows `winget install jedisct1.minisign` or the zip from
<https://github.com/jedisct1/minisign/releases>; macOS `brew install minisign`;
Debian/Ubuntu `sudo apt install minisign`.

In a folder **outside** the repository:

```
minisign -G -E -p lisek-main.pub  -s lisek-main.key
minisign -G -E -p lisek-spare.pub -s lisek-spare.key
```

`-E` (minisign 2 and newer; leave it out in older versions, which do not know it) makes the
classic Ed25519 key, whose `.pub` starts with `RW`. Without it minisign 2 makes a post-quantum
key (`U0w…`). The app accepts both, but minisign 0.12 and older cannot use the new kind.

minisign asks for a password for each key; use two different ones and keep them in a
password manager.

- `lisek-main.key`: on the computer used for releases, plus a copy on an encrypted USB
  stick.
- `lisek-spare.key`: only offline (for example a second USB stick in another place). It
  is not needed day to day.

## 2. Put the public keys into the app (once)

Copy the two `.pub` files over the placeholders and commit them. They are public.

```
assets/update-keys/main.pub    <- lisek-main.pub
assets/update-keys/spare.pub   <- lisek-spare.pub
```

Until both are there, the release job stops with an error on purpose: a build without
keys could never update itself. Versions up to 0.4.7 do not check signatures, so they
update to the first signed release as usual; from that version on the check applies.

## 3. Sign a release

**Variant A, on your computer (recommended).**

1. Push the tag as before. CI builds the packages and makes a **draft** release, which
   apps do not see yet.
2. Sign it (minisign asks for the key's password):

   ```
   powershell -ExecutionPolicy Bypass -File scripts\sign-release.ps1 -Tag v0.5.0 -Key D:\Keys\lisek-main.key
   ```

   or `scripts/sign-release.sh v0.5.0 ~/keys/lisek-main.key`. With the GitHub CLI the
   script downloads the sums and uploads the signature. Without it, download
   `SHA256SUMS` from the draft, pass it as `-SumsFile` (third argument of the `.sh`)
   and add the resulting `SHA256SUMS.minisig` to the draft.
3. Press **Publish release** on GitHub.

**Variant B, in GitHub Actions.** The steps to add are in
[reczne-kroki/podpis-w-github-actions.md](reczne-kroki/podpis-w-github-actions.md).

| | A: on your computer | B: in GitHub Actions |
|---|---|---|
| Work per release | One command and one click | None |
| Someone takes over the GitHub account | Cannot sign: installed apps refuse their release | Can run the signing and reach every app |
| Someone changes the packages on GitHub before signing | Not noticed: you sign the sums CI wrote. Check that the run is yours | Not noticed |

Use A for the main key. If B is used at all, give it its own key, so it can be dropped
without touching the main one.

## 4. Change a key (rotation)

A new key reaches users only through an update signed with a key they already trust.

1. Make a new pair and put its public key in place of the one being replaced.
2. Release that version signed with the **other**, unchanged key.
3. From then on the new key may sign too. People who skipped that version still trust
   only the old pair, so keep signing with the unchanged key for a few releases.

Change one key at a time, never both in one release.

## 5. When something goes wrong

- **The main key is lost** (or its password): sign with the spare key and replace the main
  one as in section 4. Users notice nothing.
- **A key may have been stolen:** the same, at once, and do not use the stolen key again.
  Versions already installed keep trusting it until they update, so publish quickly and
  tell people to update.
- **Both keys are lost:** installed apps refuse every further update. Make two new keys,
  release, and ask people to install that version by hand from GitHub.
