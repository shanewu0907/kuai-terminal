# Kuai APT operator checklist

This template belongs at the root of **shanewu0907/apt**. Do not put a private key or a real secret in the repository.

## Provisioning

- Protect main and workflow changes. In [Pages settings](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages) choose GitHub Actions. Restrict both environments `apt-signing` and `github-pages` to main. Require a trusted reviewer for signing. Monitor Actions failures and scheduled workflow inactivity. Review and pin action revisions to trusted commit hashes before provisioning secrets.
- Keep the OpenPGP certification key and revocation material offline. On an offline workstation prepare a dedicated expiring signing subkey. Export only its public certificate (binary OpenPGP format, including the public primary) to `kuai-archive-keyring.gpg` at the repository root. Publish the full primary and signing fingerprints independently. Set repository variable `APT_SIGNER` to the uppercase 40-character signing subkey fingerprint.
- Store only the base64 encoding of the unattended signing subkey export as `APT_SIGNING_SUBKEY_B64` in the **apt-signing environment**. Use GnuPG's `--export-secret-subkeys 'FULL_SUBKEY_FINGERPRINT!'` with the exact selector. Verify in an isolated offline keyring that the export contains a primary stub and exactly one usable secret signing subkey. Never upload the primary secret key, a general-purpose keyring or a passphrase. Treat the export as a live credential.
- Dispatch the Pages workflow on main after the first publication. Every six hours it also checks public releases of shanewu0907/kuai-terminal. It ignores drafts, selects the highest numeric version per channel, and requires beta tags to be prereleases. Each channel starts at its first publication. A scheduled run skips unchanged versions and refuses downgrades. Manual dispatch forces a rebuild, including after rotation. Review channel changes for accidental removals or downgrades.
- Before approving, compare proposed tags and the unsigned artifact with the reviewed release. The workflow checks GitHub asset digests, SHA256SUMS and Debian control fields. These checks depend on the upstream GitHub account. The isolated signer produces InRelease and Release.gpg and verifies both with gpgv before Pages deployment. Only the latest package per channel is retained. Confirm versions.json, metadata and both architectures on the published site.

## Client verification

On a disposable Debian or Ubuntu test machine, download the **public** key and compare its full fingerprints to an independently authenticated source before proceeding. The URL is usable only after the first deployment.

```sh
curl -fSLo kuai-archive-keyring.gpg https://shanewu0907.github.io/apt/kuai-archive-keyring.gpg
gpg --show-keys --with-subkey-fingerprint kuai-archive-keyring.gpg
```

After verification, use a repository-specific [Signed-By keyring](https://manpages.debian.org/stable/apt/sources.list.5.en.html). For the beta channel, substitute `beta` for `stable` after a beta is available.

```sh
sudo install -d -m 0755 /etc/apt/keyrings
sudo install -m 0644 kuai-archive-keyring.gpg /etc/apt/keyrings/
echo 'deb [signed-by=/etc/apt/keyrings/kuai-archive-keyring.gpg] https://shanewu0907.github.io/apt/ stable main' | sudo tee /etc/apt/sources.list.d/kuai.list
sudo apt update
apt-cache policy kuai
sudo apt install kuai
```

## Rotation

The scheduled key check warns at 60 days and fails at 30 days to trigger failure notifications. Set an independent calendar reminder at 90 days. Check the primary expiry too. Add a successor subkey offline, deploy the expanded public keyring under the old signer and have clients refresh it after checking the fingerprints. Then replace the protected subkey secret and signer variable, dispatch a rebuild and test fresh and upgraded clients. Existing clients must explicitly refresh the keyring. For suspected compromise, disable signing, revoke offline, publish the revocation and replacement fingerprints independently, review releases and restore trust before resuming. Never bypass APT signature checks.
