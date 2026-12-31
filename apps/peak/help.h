#ifndef PEAK_HELP_H
#define PEAK_HELP_H

// Without a topic it lists the commands. Returns zero for an unknown topic.
int print_help(const char *topic);
int is_command(const char *name);

#endif
