// Entry point of the media helper. The library is loaded into the system Perl
// binary, which macOS allows to read "now playing" data.
//
// stdout: JSON lines written by the vendored adapter.
// stdin:  one command per line. End of file means the app is gone, so the
//         helper exits and can never outlive it.

#import <Foundation/Foundation.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#import "MediaRemoteAdapter.h"
#import "adapter/globals.h"
#import "private/MediaRemote.h"

// Keep in step with `exit_reason` in src/macos/helper.rs.
enum { EXIT_FUNCTIONS_MISSING = 5 };

static void run_command(const char *line) {
    if (strcmp(line, "toggle") == 0) {
        g_mediaRemote.sendCommand(kMRTogglePlayPause, nil);
    } else if (strcmp(line, "next") == 0) {
        g_mediaRemote.sendCommand(kMRNextTrack, nil);
    } else if (strcmp(line, "previous") == 0) {
        g_mediaRemote.sendCommand(kMRPreviousTrack, nil);
    } else if (strncmp(line, "seek ", 5) == 0) {
        g_mediaRemote.setElapsedTime(strtoull(line + 5, NULL, 10) / 1e6);
    }
}

static void read_commands(void) {
    static char buffer[128];
    static size_t used = 0;

    ssize_t count = read(STDIN_FILENO, buffer + used, sizeof(buffer) - used);
    if (count < 0 && (errno == EINTR || errno == EAGAIN)) {
        return;
    }
    if (count <= 0) {
        _exit(0);
    }
    used += (size_t)count;

    char *start = buffer;
    char *end;
    while ((end = memchr(start, '\n', used - (size_t)(start - buffer)))) {
        *end = '\0';
        run_command(start);
        start = end + 1;
    }
    used -= (size_t)(start - buffer);
    memmove(buffer, start, used);
    if (used == sizeof(buffer)) {
        // No command is this long.
        used = 0;
    }
}

void nimb_media_run(void) {
    if (!g_mediaRemote.registerForNowPlayingNotifications ||
        !g_mediaRemote.getNowPlayingInfo || !g_mediaRemote.getNowPlayingClient ||
        !g_mediaRemote.getNowPlayingApplicationPID ||
        !g_mediaRemote.getNowPlayingApplicationIsPlaying ||
        !g_mediaRemote.sendCommand || !g_mediaRemote.setElapsedTime) {
        _exit(EXIT_FUNCTIONS_MISSING);
    }

    dispatch_source_t input = dispatch_source_create(
        DISPATCH_SOURCE_TYPE_READ, STDIN_FILENO, 0, g_serialdispatchQueue);
    dispatch_source_set_event_handler(input, ^{
      read_commands();
    });
    dispatch_resume(input);

    adapter_stream();
    _exit(0);
}
