# SPDX-License-Identifier: AGPL-3.0-or-later
"""Errors the runner reports to the operator."""


class RunnerError(Exception):
    """A run cannot be planned, replayed or analysed; the message says why and where."""
