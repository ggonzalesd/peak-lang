#ifndef CAUCE_TEST_H
#define CAUCE_TEST_H

// Runs "cauce test". The arguments are paths, --filter with its text and --ci.
// Returns the exit status, or a negative number after a usage error.
int test_command(int count, char **arguments);

#endif
