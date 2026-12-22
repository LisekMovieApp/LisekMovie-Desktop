# Variant B: signing in GitHub Actions

Optional, and weaker than signing on your own computer: whoever can push to this
repository can make the workflow sign. See the comparison in
[../RELEASE_SIGNING.md](../RELEASE_SIGNING.md). Not enabled; the owner adds it by hand.

1. Make a separate key pair for CI (`minisign -G -p lisek-ci.pub -s lisek-ci.key`) and put
   `lisek-ci.pub` in `assets/update-keys/spare.pub`. The main key stays offline.
2. In the repository: **Settings → Environments → New environment** `release-signing`, with
   yourself as a required reviewer, so each signing waits for your click.
3. In that environment add two secrets: `MINISIGN_KEY` (the whole text of `lisek-ci.key`)
   and `MINISIGN_PASSWORD`.
4. In `.github/workflows/ci.yml`, job `release`: add `environment: release-signing` under
   `runs-on`, add the step below just before "Draft release", and change `draft: true` to
   `draft: false` there. The environment then also holds back the dry run on pull requests,
   so limit it with
   `environment: ${{ startsWith(github.ref, 'refs/tags/v') && 'release-signing' || '' }}`.

```yaml
      - name: Sign the checksums
        if: startsWith(github.ref, 'refs/tags/v')
        shell: bash
        env:
          MINISIGN_KEY: ${{ secrets.MINISIGN_KEY }}
          MINISIGN_PASSWORD: ${{ secrets.MINISIGN_PASSWORD }}
        run: |
          set -euo pipefail
          sudo apt-get update
          sudo apt-get install -y minisign
          key="$RUNNER_TEMP/minisign.key"
          trap 'rm -f "$key"' EXIT
          (umask 077 && printf '%s\n' "$MINISIGN_KEY" > "$key")
          printf '%s\n' "$MINISIGN_PASSWORD" |
            minisign -S -s "$key" -m out/SHA256SUMS -t "LisekMovie Desktop $GITHUB_REF_NAME"
          minisign -V -p assets/update-keys/spare.pub -m out/SHA256SUMS
```

`minisign` is packaged from Ubuntu 23.04 on, so the job must run on `ubuntu-24.04`. These
steps were written without a run on GitHub (they need the owner's key): try them on a
pre-release tag such as `v0.5.0-rc1` first.
