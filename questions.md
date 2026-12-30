Treat configured sentinel names as exact registry keys. This avoids interpreting a comma or whitespace as an empty CLI filter that runs the whole catalog. Use the existing release binary for the local check.

Treat an empty or missing sentinel list as invalid on unfiltered runs, consistent with the plan's nightly validation. Explicit state and suite filters still bypass that policy.
