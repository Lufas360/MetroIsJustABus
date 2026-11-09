"""How the network tool speaks to the person running it (NET-006, R3)."""
import sys


def stop(failed, why, how_to_fix):
    """Stops the tool. Used only for an input that is missing or cannot be read."""
    print(f"FAILED: {failed}\nWHY: {why}\nHOW TO FIX: {how_to_fix}", file=sys.stderr)
    sys.exit(1)


def stop_unreadable(path, cause):
    """Stops the tool for one input file, naming it."""
    stop(
        f"The input {path} could not be read ({cause}).",
        "The snapshot is built from this file, so without it there is no result.",
        "Check that the path is right and that the file is complete. Download it again if needed.",
    )


class Reporter:
    """Collects the disagreements between sources into the gaps of the source record."""

    def __init__(self, seeded_gaps):
        self.gaps = {gap["subject"]: dict(gap) for gap in seeded_gaps}

    def warn(self, subject, detail, outcome, source_id):
        """Prints a warning and records it, unless that subject is already recorded."""
        print(f"WARNING {subject}: {detail} Outcome: {outcome}", file=sys.stderr)
        self.gaps.setdefault(
            subject,
            {
                "id": subject,
                "subject": subject,
                "description": detail,
                "handling": outcome,
                "source_id": source_id,
            },
        )

    def sorted_gaps(self):
        return [self.gaps[subject] for subject in sorted(self.gaps)]
