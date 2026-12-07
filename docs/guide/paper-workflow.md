---
title: From draft to camera-ready
description: One workflow for a machine-learning paper on Overleaf with Overfull and proofback. Check before you submit, bring reviewer comments back to the source, and check again before you resubmit. Browser first, no install.
order: 2
section: Start
---

This is the whole loop for a paper written on Overleaf, with two free tools that
run in your browser and upload nothing:

- **Overfull** checks the paper before you send it: references, the PDF and the
  venue's rules.
- **[proofback](https://amet13.github.io/proofback/)** starts after someone has
  read it: it puts each reviewer mark on the line of your source it is about.

You need no install for steps 1 and 3. Step 4 is optional and uses the command line.

## 1. Before you submit

1. In Overleaf, choose **Menu, Download, Source**.
2. Open the [browser check](https://amet13.github.io/overfull/check/) and drop the
   zip on it. Also drop the PDF and the log if you want the PDF checks.
3. Pick your venue (NeurIPS, ICLR, ICML, CVPR, ACL and others). Read the report from
   the top: a reference that no index knows is the one that gets a paper
   desk-rejected.

The report names the file and line of each problem. Fix them in Overleaf, download
again and drop the new zip. Nothing leaves your computer.

## 2. Check on every change (optional)

Link the Overleaf project to GitHub and add the
[Action](./action.md). The same checks then run on every push, with the same rule ids
as the browser. See [Use with Overleaf](./migrate-from-overleaf.md).

## 3. After the reviews

When a supervisor, a co-author or a reviewer sends back an annotated PDF:

1. In Overleaf, open **Logs and output files** and download `output.synctex.gz`.
   It lets proofback find exact words instead of only the line.
2. Open the [proofback app](https://amet13.github.io/proofback/app/), and give it the
   annotated PDF, the SyncTeX file and the source zip.
3. Each mark appears next to the line of your source it refers to, with how sure
   proofback is: exact characters, the line, or only the page.

## 4. Keep the record and check again

On your own computer, `proofback import review.pdf` keeps the notes in `.proofback/`
next to your sources, and `proofback resolve` records what you did about each one.
Overfull reads that record in two ways:

- **A reviewer note on a doubtful reference.** If an open note sits on a line that
  cites a reference Overfull could not confirm (it differs from its record, was not
  found or could not be verified), the report adds
  [`reviewer-flagged-reference`](./references.md). It shows the key, the file and the
  line, and never the reviewer's text or name.
- **Do not upload the notes.** [`review-records-in-source`](./venues.md) warns when
  `.proofback/` is in the source you are about to send to arXiv or a venue, and
  makes it an error on a blind venue when a round names its reviewers.

Run `overfull check` again before you resubmit, and `overfull diff` for a PDF with the
changes highlighted.

## Both tools, one parser

Both print JSON and SARIF with the same location object, exit codes and top-level
fields, so an agent or an editor extension reads both the same way. The shared
specification is [Interop v1](https://github.com/Amet13/overfull/blob/main/docs/interop.md).
