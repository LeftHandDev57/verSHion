# verSHion UI baseline (desktop build)

STATUS: **DRAFT, not yet confirmed by the owner.** The owner has said verSHion's overall layout and character are
approved; individual quirks are not. Everything under "Preferences" and "Known quirks" is the agent's reading of the
screenshots. A climb may not start until the owner has corrected and approved it.

- Approved build: commit `105a73c889046d9a75a859b02e75dfc7035293dd` (branch `ai-upstream-cleanup`), built from a clean
  `git archive` of that commit, so the uncommitted edits in `src/ai.rs`, `src/ditto.rs` and `prompts/ditto-convert.md`
  are NOT in these shots (they are not UI changes).
- Captured: 2026-11-19, `cargo build --bin vershion` (debug), run under Xvfb at 1440x900, scale 1.0 (the earlier climbs
  used a 1.7 scale on a 2600x1700 screen; frames here are not pixel-comparable with those).
- Data: a scratch store (`VERSHION_STORE_DIR`, not the owner's real data) seeded with `VERSHION_SEED=1`: one bank
  ("Solar System - Practice", 3 questions), one exam ("Solar System - Quiz"). The first-run alpha popup was marked
  seen. Screens opened with `VERSHION_SCREEN=<screen>`, shots with `VERSHION_SHOT`.
- Shots: `baseline-shots/` (16 files). Dark = `{"dark": true}` in the scratch `settings.json`.
- Headless caveat: the pointer sits mid-window, so whatever is under it shows hover or tooltip state (visible on the
  bank screen). Fine as long as every round is shot the same way.

## Representative screens (the protected set)

| Screen | File |
|---|---|
| Get Started (empty store) | `welcome-empty-light-1440.png` |
| Home | `home-light-1440.png`, `home-dark-1440.png` |
| Banks list | `banks-light-1440.png` |
| Bank (outline, filters, question cards) | `bank-light-1440.png`, `bank-dark-1440.png` |
| Exams list | `exams-light-1440.png` |
| Exam editor (page setup, paper preview, question bank panel) | `exam-light-1440.png`, `exam-dark-1440.png` |
| Import | `imports-light-1440.png`, `imports-dark-1440.png` |
| Figures gallery | `figures-light-1440.png`, `figures-dark-1440.png` |
| Grade (no work yet) | `grade-light-1440.png` |
| Account (the Settings screen is this page) | `account-light-1440.png`, `account-dark-1440.png` |

Not yet captured (add before a climb touches them): Grade with real submissions and the word panel, Shared / circles /
admin, Figures editor, Export dialog and Export history, import results with real files, error and empty-bank states,
narrower windows (min 760x520), the web build (`dist-web`), the 1.7 desktop scale.

## Preferences to preserve (CONFIRM OR CORRECT EACH)

1. **Warm paper palette.** Light: cream page with a faint graph-paper grid, white-cream cards, warm brown text. Dark: the
   same hue family, warm dark brown, not blue-black. The sun/moon switch sits at the bottom of the sidebar. The exam
   preview and figure sheets stay paper-white in dark mode (they preview the printed sheet).
2. **Serif for titles, sans for everything else.** Large serif page titles ("Welcome back.", "Figures", "Grade"),
   serif card and section titles; small caps-style section labels (RECENT EXAMS, OUTLINE, TOPICS); sans body.
3. **Dark brown left rail** with icon + label items (Home, Banks, Exams, Grade, Import, Figures, Shared, Account) and the
   active item as a yellow rounded tile. Same rail on every screen except Get Started.
4. **Deep green primary actions** (New exam, Add question, Export, Get started / "Make your first Question Bank");
   outlined secondary buttons; small rounded pill chips for filters and tags.
5. **Rounded cards with thin warm borders**, generous padding, soft; breadcrumb above a big title; summary pills
   (banks / exams / questions) top-right on Home.
6. **Meaning in colour dots**: question types (green multiple choice, amber true/false, teal fill-in), "In exam" yellow
   tag, green check for used. Keep them.
7. **Exam editor layout**: floating top bar (breadcrumb, Saved, File / Edit / Format, undo, redo, Save, Export history,
   Export), a page-setup strip (paper, heading size, point size, margins, blanks, zoom), the paper preview centre, and a
   question-bank panel at right with search, filters, and add / in-exam toggles.
8. **Bank layout**: outline and topics at left with counts, search / sort / difficulty on top, question cards in a grid
   (list toggle available), with Add question, Import, Share, Export, Details, Preview as the action row.
9. **Get Started** hero: serif headline, one green button, a "paper stack" preview of a real exam, and a four-step
   "How it works" strip.
10. **A "Report an issue" pill** pinned bottom-right on every screen; a footer rule and a one-line reassurance
    ("Saved on this machine ...").

## Known quirks (legitimate climb targets, CONFIRM WHICH YOU CARE ABOUT)

Observed by the agent, unverified against what the owner actually dislikes:

- Bank screen: the hover tooltip ("Right-click for Duplicate and Delete ...") overlaps the "Showing 3 of 3 - click a card
  to edit it" line, so both read as garbled text. May be a headless-pointer artefact; check with a real pointer.
- Grade screen: a faded "Add student work" button floats over the footer rule at bottom-right and sits level with
  "Report an issue".
- Exam sheet: the tiny "0 lines of work space" label crosses the answer-space rule on question 2.
- Account page: content stops at x=1294 while Home, Bank and Figures run to x=1406, so the right edge is inconsistent.
- Figures: the "Search figures..." field is grey on cream and nearly disappears; it also sits low against the filter pills.
- Question cards on the bank screen leave a large empty area under short questions (TF, fill-in).

## Protected behaviours (must not get worse in any climb)

- Primary actions look clickable (green fill) and disabled / saved states stay legible.
- The rail stays visible on every working screen with the active item obvious.
- Question-type colours and the In-exam / used markers keep their meaning in both themes.
- Exam and figure previews stay paper-white; printed output must not change.
- Text contrast in both themes, and no clipped or overlapping labels at 1440x900.
- The repo's own tests (`cargo test`, kittest harnesses) stay green; no test weakened to make a look pass.

## Direction changes (always need the owner)

Palette or the warm hue family, the serif / sans pairing, the rail (position, content, active style), card radius and
border style, the exam editor or bank layout, density, or the button style.
