# Code signing policy

Windows downloads are not signed yet. This policy is for the releases that will be.

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

In a signed release these Windows files will have a signature: `agent-manager.exe`, `am.exe` and the installer. GitHub Actions builds them from this repository, and an approver approves each signing request by hand.

## Team

- Authors and committers: [roverflow](https://github.com/roverflow)
- Reviewers: [roverflow](https://github.com/roverflow), who reviews every pull request from outside contributors
- Approvers: [roverflow](https://github.com/roverflow), who approves every signing request

## Privacy policy

Agent Manager has no telemetry or analytics. It connects to other systems for these things only:

- **When the app starts**, it checks installed skills for updates at the Git hosts they came from. It also gets the list of popular skills from skills.sh, their descriptions from skills.sh, and their owners' pictures from GitHub.
- **When you browse or search for skills**, it gets lists and descriptions from skills.sh and owners' pictures from GitHub. What you type in the search is sent to skills.sh as you type.
- **When you point at a skill in the list, look up a link, or install or update a skill**, it downloads from the Git host of that skill, such as GitHub or GitLab. Pointing at a skill downloads it ahead of time, so that adding it is quick.
- **When you sync**, it sends your library and its history to the Git remote you set up, and gets changes from there. That includes your skills, tags, notes, presets and global prompt, and the name and email address in your Git settings, if any. Nothing is synced until you set up a remote.

Git connections use the credentials that Git and SSH already have on your computer. As with any connection, these services see your IP address. See the privacy policies of [skills.sh](https://www.skills.sh/privacy) and [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-privacy-statement).
