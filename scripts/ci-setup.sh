#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
# Fetches restic for the tests, from a pinned address with a checked hash.
set -euo pipefail
node scripts/get-tools.mjs
