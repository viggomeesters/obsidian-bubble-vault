# Security policy

Bubble Vault reads and writes files in your vault. Bugs that could write outside the vault, overwrite content without a drift check, or delete a folder that still holds files are treated as security issues.

## Reporting

Please report security issues privately through GitHub's **Report a vulnerability** button on the repository's Security tab. Do not open a public issue.

You can expect an acknowledgement within a week. Fixes are released as soon as they are verified.

## Supported versions

Only the latest release gets security fixes. Fixes land on `main` first and ship in the next release; update to it rather than patching an older version.
