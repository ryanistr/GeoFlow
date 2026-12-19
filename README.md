![GeoFlow, with fiber routes crossing a globe](docs/geoflow.svg)

# GeoFlow

[![Desktop builds](https://github.com/ryanistr/GeoFlow/actions/workflows/build.yml/badge.svg)](https://github.com/ryanistr/GeoFlow/actions/workflows/build.yml)
[![Latest release](https://img.shields.io/github/v/release/ryanistr/GeoFlow?color=19715e)](https://github.com/ryanistr/GeoFlow/releases/latest)
![Linux and Windows](https://img.shields.io/badge/Desktop-Linux%20%7C%20Windows-123e4c)
![KML and KMZ](https://img.shields.io/badge/Maps-KML%20%7C%20KMZ-19715e)

GeoFlow turns a batch of fiber-to-the-home (FTTH) maps into organized KMZ files, one per project. Review cable routes, poles and terminals under consistent folder names, then check each map for missing or misplaced assets before handoff.

## Table of contents

[Main goal](#main-goal) · [Screenshots](#screenshots) · [Installation](#installation) · [How it works](#how-it-works) · [How to use GeoFlow](#how-to-use-geoflow) · [Features](#features) · [Supported capabilities](#supported-capabilities) · [System requirements](#system-requirements) · [Credits and acknowledgments](#credits-and-acknowledgments)

## Main goal

When two crews label the same kind of equipment differently, a reviewer has to learn each map before checking the design. GeoFlow gives every project a familiar layout so the reviewer can spend that time on questions like “Is this terminal connected?” and “Are these two poles duplicates?”

## Screenshots

**Before the run.** Check the input queue and choose which stages to apply.

![GeoFlow in dark mode with sample FTTH projects queued](docs/queue.png)

**After the run.** Review the projects and their output files in light mode.

![GeoFlow in light mode after processing the sample maps](docs/results.png)

## Installation

| Desktop | Install | Launch |
| --- | --- | --- |
| Linux | [Copy the one-line curl command](docs/linux.md#install-or-update) after checking the Qt requirements. | Open **geoflow** from your terminal. |
| Windows | Download **GeoFlow-Setup.exe** from [GitHub Releases](https://github.com/ryanistr/GeoFlow/releases/latest) and run it. | Choose **GeoFlow** in the Start menu. |

## How it works

GeoFlow can combine individual maps or start with a bulk KMZ. Each selected stage builds on the previous one. Only the final result for each project goes into **Output**.

| Stage | What changes in the map |
| --- | --- |
| Split projects | Each project gets its own KMZ. |
| Group by level | Network assets move into Cluster, Feeder or Subfeeder groups. Uncertain matches can go to Review. |
| Organize folders | Lines, poles, joint closures, distribution terminals and coverage points get consistent locations. |
| Standardize icons | Matching asset types share placemark symbols and line styles. |

## How to use GeoFlow

1. Drop KML or KMZ files into GeoFlow, or place them in the **Input** folder. On Linux the workspace is **GeoFlow** in your home folder. On Windows it’s **Documents › GeoFlow**.
2. Choose **Standardize**. Keep all four stages for a complete pass, or select just the stages you need.
3. Select **Run**. Open **Output** to inspect the resulting maps in your preferred KMZ viewer.
4. Switch to **Validate** and select **Output** to check the new files. Choose **Input** instead to check an existing delivery directly.
5. Read the findings before using **Fix All**. Corrections go to **Output**, so keep a copy of any previous results you need. Re-validate the corrected maps and review outstanding findings.

## Features

- Keep the input folder hierarchy when separate crews deliver files in different subfolders.
- Resume an interrupted batch when the inputs and settings still match.
- Add purchase order and vendor details to delivery filenames using a spreadsheet.
- Switch between English and Bahasa Indonesia, or choose a light or dark workspace.

## Supported capabilities

| Capability | Coverage |
| --- | --- |
| Map intake | Individual KML and KMZ files, nested folders and multi-project KMZ archives |
| Validation | Required asset groups, cable capacity and length, nearby duplicates, placement and styling |
| Metadata | CSV and XLSX tables keyed by project code |
| Delivery | Per-project KMZ files and a JSON run summary |

## System requirements

- **Linux:** x86-64 desktop with glibc 2.39 or newer (the release is built on Ubuntu 24.04) and Qt 6 Quick. See the [Ubuntu and Arch package lists](docs/linux.md).
- **Windows:** 64-bit Windows 10 or 11. The installer includes Qt.
- **Both:** A writable workspace with room for the source maps, temporary files and finished projects.

## Credits and acknowledgments

[Ryanistr](https://github.com/ryanistr) maintains GeoFlow. Thanks to the [Rust](https://www.rust-lang.org/) and [Qt](https://www.qt.io/) communities for the desktop tools, the [Open Geospatial Consortium](https://www.ogc.org/standard/kml/) for the KML standard, and Google for the KML icons referenced in exported maps.
