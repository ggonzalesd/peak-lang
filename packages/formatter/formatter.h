#ifndef CAUCE_FORMATTER_H
#define CAUCE_FORMATTER_H

#include <stdio.h>

// Format a checked, seekable script. Both streams remain owned by the caller.
const char *format_script(FILE *source, FILE *output);

#endif
