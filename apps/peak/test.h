#ifndef PEAK_TEST_H
#define PEAK_TEST_H

// Runs "peak test". The arguments are paths, --filter with its text and --ci.
// Returns the exit status, or a negative number after a usage error.
int test_command(int count, char **arguments);

#endif
