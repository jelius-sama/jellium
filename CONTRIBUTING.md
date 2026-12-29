# Contributing to Jellium

Thanks for wanting to contribute to Jellium. Before sending a patch, read the
**AI policy** below carefully — patches that violate it will be rejected on
sight. After that, you'll find the complete guide to submitting `git` patches
over email.

Also read [`AGENTS.md`](AGENTS.md) for workspace layout, architectural rules,
and coding conventions (no `?` operator, explicit `return`, and user-facing
strings in `assets/i18n/en-US/app.ftl`).

---

## AI Usage Policy

AI assistance **is allowed** in Jellium, under strict rules.

### Who can use AI, and how

- **You must be a developer who knows how to program.** Full agentic workflows
  are allowed, as long as *you* actually understand the language, the codebase,
  and every line of code in the patch you submit.
- **No pure vibe coding.** You cannot blindly accept agent output and dump it
  into a patch series. You are responsible for directing the design, reviewing
  the diff, running checks, and defending every decision during code review. If
  you cannot explain why a change works or what edge cases it affects, do not
  send it.
- **Reasonable, technical prompts only.** Guide the AI like an engineer
  specifying a task — name the file, invariant, constraint, or failure mode.
  Low-effort garbage prompts are not acceptable.

Examples of **unacceptable** low-effort prompts:
- `"Implement x, make no mistake"`
- `"Feature x didn't work, fix the issue, make no mistake or you go to jail."`
- `"Make this screen look better"` with no design, constraints, or target files

Examples of **reasonable** engineering prompts:
- Pointing to the exact module and invariant, specifying how errors should be
  handled without `?`, stating which behavior must stay unchanged, and asking
  for unit tests on pure logic.
- Giving reproducible symptoms, relevant code paths, and constraints so the
  agent fixes the root cause instead of papering over it.
- Asking the AI to help you understand and evaluate options before writing
  code — for example, explaining what `x` is, comparing the best ways to
  implement it, analyzing the complexity and efficiency of different
  approaches, and reasoning about where and how it ideally belongs in the
  codebase.

### Attribution

If an AI model or coding agent authored or significantly assisted with a commit,
credit it accurately in the commit metadata (e.g., author and `Signed-off-by:`
or a `Co-developed-by:` trailer), without parenthesized thinking/effort levels.
See [`CREDITS`](CREDITS) for how contributors are listed.

### Strictly Forbidden: Anthropic Models and Tooling

The use of **any** Anthropic AI model (Claude, all variants) or Anthropic
tooling (Claude Code, Claude Desktop, Anthropic SDK/CLI workflows, etc.) is
**strictly forbidden** for any contribution to Jellium. Patches created with
Anthropic models or tooling will be rejected immediately.

Why:

1. **Pure hypocrisy over who gets to use AI.** Anthropic lectures the world
   about "safety" and acts like it gets to dictate how AI should be used and
   who is allowed to touch it, gatekeeping access behind moralizing policies
   whenever it suits their PR or business interests.
2. **Double standards on training data vs. distillation.** Anthropic throws a
   fit over distillation — treating other people learning from model outputs as
   some unforgivable sin — while building its entire business by hoovering up
   public data with zero respect for attribution or licensing. That is blatant
   hypocrisy: "rules for thee, not for me."
3. **Malware and spyware in their own desktop app.** Anthropic expects users to
   trust them as the self-appointed adults in the room while shipping invasive
   data collection and keylogger-style spyware behavior inside their own
   desktop software.
4. **The absurd keylogger double standard.** Ask Claude to help build a
   keylogger for legitimate reasons and it immediately refuses and scolds you
   like a schoolteacher — yet Claude's own desktop app shipped with keylogging
   and user-tracking bullshit baked straight in.

Bottom line: Anthropic's behavior is hypocritical, self-righteous bullshit —
preaching ethics to everyone else while scraping unlicensed work, restricting
users, and shipping spyware-grade crap themselves. Keep Anthropic models and
tools completely out of this repository.

---

## Submitting Patches by Email

This Forgejo instance is self-hosted with sign-ups disabled, so there are no
drive-by pull requests. Contributions arrive as plain-text `git` patches sent
by email — the same workflow the Linux kernel uses.

**Patch recipient:** `personal@jelius.dev`
**Repository:** `https://git.jelius.dev/jelius-sama/jellium`

### 1. One-time Git setup

Set your identity:

```sh
git config --global user.name "Your Name"
git config --global user.email "you@example.com"
```

Configure `git send-email` for your SMTP server (example for standard STARTTLS
on port 587 — adjust host, port, and user for your mail provider):

```sh
git config --global sendemail.smtpserver smtp.example.com
git config --global sendemail.smtpserverport 587
git config --global sendemail.smtpencryption tls
git config --global sendemail.smtpuser you@example.com
```

Do **not** store plaintext passwords in `~/.gitconfig`. Let `git send-email`
prompt for your password (or app password) or configure a credential helper /
`msmtp`.

If `git send-email` is not installed yet:
- **Fedora:** `sudo dnf install git-email`
- **Debian / Ubuntu:** `sudo apt install git-email`
- **Arch Linux:** `sudo pacman -S git` (needs `perl-authen-sasl` / `perl-io-socket-ssl` for SMTP TLS)

For a full provider-specific walkthrough (Gmail, Fastmail, Proton Bridge,
`msmtp`, etc.), see [git-send-email.io](https://git-send-email.io).

*(Optional, recommended)* Sign your commits with GPG (`git commit -S`):
```sh
git config --global user.signingkey <YOUR_KEY_ID>
git config --global commit.gpgsign true
```

### 2. Clone and create a branch

```sh
git clone https://git.jelius.dev/jelius-sama/jellium
cd jellium
git checkout -b fix/short-descriptive-name origin/main
```

Keep your branch based on an up-to-date `main`:

```sh
git fetch origin
git rebase origin/main
```

### 3. Make focused, well-formed commits

- **One logical change per commit.** Do not mix formatting, refactors, and bug
  fixes in the same patch.
- **Kernel-style commit message:**
  - Subject: `subsystem: concise imperative summary` (around 50 characters, no
    trailing period), e.g.:
    - `screens/player: place backward seek OSD on left side`
    - `jellyfin: add user rename endpoint`
  - Blank line, then a body wrapped at 72 characters explaining **what** changed
    and **why** (not a line-by-line narration of the diff).
  - End with a `Signed-off-by:` trailer (`git commit -s` adds it automatically)
    certifying you have the right to submit the patch under `GPL-3.0-or-later`.
- **Follow `AGENTS.md`:**
  - No `?` operator and explicit `return` statements (except Sonora-derived
    `crates/ui`, `crates/i18n`, `crates/icons`).
  - Put user-facing strings in `assets/i18n/en-US/app.ftl`.
  - Use American English and plain engineering prose.
  - Keep display/runtime testing caveats in your cover letter or email reply,
    not inside commit messages or code comments.

Example:

```sh
git commit -s -S
```

If this is your first contribution and you want to appear on `Settings > About`,
you can also include a patch updating [`CREDITS`](CREDITS) (sorted by family
name under `LC_ALL=C`; omit `S:`).

### 4. Run checks before formatting patches

Run the workspace checks before formatting your patches. If you have access to
a display, also test the affected UI directly; if you are working in a headless
environment (no display server), do not launch the GUI binary and note what
still needs display verification in your cover letter (or below `---` on a
single patch):

```sh
cargo clippy --workspace --all-targets
cargo test --workspace
cargo build --workspace
```

### 5. Generate patches with `git format-patch`

For a **single commit**:

```sh
git format-patch -1 HEAD -o /tmp/jellium-patches
```

For a **multi-commit series** against `origin/main` (adds a `0000-cover-letter.patch`):

```sh
git format-patch --cover-letter origin/main -o /tmp/jellium-patches
```

Edit `0000-cover-letter.patch` to replace `*** SUBJECT HERE ***` and
`*** BLURB HERE ***` with a short summary of the series, how you tested it,
and anything that still needs display/runtime verification if you could not run
the app.

For a **single patch**, you can add reviewer-only notes (testing notes,
questions, "needs display verification") right under the `---` separator line
in the `.patch` file — `git am` automatically strips everything between `---`
and the diff when applying.

### 6. Review and dry-run before sending

Inspect the generated files first:

```sh
ls -la /tmp/jellium-patches
git send-email --dry-run --to=personal@jelius.dev /tmp/jellium-patches/*.patch
```

Check:
- `From:` matches your real sender address.
- Subject lines are accurate and follow `subsystem: summary`.
- `Signed-off-by:` is present on every patch.
- No unintended files, stray edits, or unrelated formatting changes slipped in.
- No Anthropic models or tooling were used.

### 7. Send the patch series

```sh
git send-email --to=personal@jelius.dev /tmp/jellium-patches/*.patch
```

When prompted, review the headers and confirm with `y`. `git send-email` sends
plain-text, unwrapped patches with proper `In-Reply-To` threading automatically.

### 8. Responding to review and sending v2+

Reviews happen by plain-text reply. Keep the conversation threaded and reply
inline under the specific lines you are answering (do not top-post HTML mail).

When asked to revise your series:

1. Amend or rebase your commits on the same branch (`git rebase -i origin/main`).
2. Regenerate the series with `-v2` (then `-v3`, etc.):
   ```sh
   git format-patch -v2 --cover-letter origin/main -o /tmp/jellium-patches-v2
   ```
3. Document what changed since `v1` in the cover letter (or below `---` on a
   single patch):
   ```text
   Changes in v2:
   - Fix edge case when segment list is empty
   - Split unrelated cleanup into patch 2
   ```
4. Thread it under the original cover letter / patch using the `Message-ID`
   header from the previous mail:
   ```sh
   git send-email \
     --to=personal@jelius.dev \
     --in-reply-to="<previous-message-id@example.com>" \
     /tmp/jellium-patches-v2/*.patch
   ```

### Common pitfalls

- **Never paste patches into an HTML email client.** Rich-text clients wrap
  long lines, convert tabs to spaces, and break `git am`. Always use
  `git send-email`.
- **Never send a `git diff` instead of `git format-patch`.** A bare diff loses
  your commit message, author, and `Signed-off-by:` trailer.
- **Check your base branch.** Always rebase onto the latest `origin/main`
  before running `git format-patch`.
- **Remove temporary patch directories** once sent so you do not accidentally
  re-send old `v1` files alongside `v2`.
