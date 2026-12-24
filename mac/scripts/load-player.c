// Starts the player engine of a built app, as the core does, and says which file every library came from
// (scripts/check-bundle). A core whose engine does not start tells Segno all the same that it can play.
#include <dlfcn.h>
#include <mach-o/dyld.h>
#include <stdio.h>
#include <string.h>

int main(int count, char **arguments) {
    char path[4096];
    snprintf(path, sizeof path, "%s/libmpv.2.dylib", arguments[1]);
    // Lazily, as the app does: two functions for choosing an output device are missing in every libmpv without Cocoa.
    void *library = dlopen(path, RTLD_LAZY);
    if (!library) return fprintf(stderr, "%s\n", dlerror()), 1;
    void *(*create)(void) = dlsym(library, "mpv_create");
    int (*set)(void *, const char *, const char *) = dlsym(library, "mpv_set_option_string");
    int (*initialize)(void *) = dlsym(library, "mpv_initialize");
    char *(*property)(void *, const char *) = dlsym(library, "mpv_get_property_string");
    void (*destroy)(void *) = dlsym(library, "mpv_terminate_destroy");
    void *engine = create();
    // libmpv looks at filters only when a song plays. The player's own tests do that, with the same library.
    if (!engine || set(engine, "ao", "null") || initialize(engine))
        return fprintf(stderr, "the engine in %s does not start\n", path), 1;
    // What the list of the bundled libraries says of it.
    char expected[64];
    snprintf(expected, sizeof expected, "mpv v%s", arguments[2]);
    const char *version = property(engine, "mpv-version");
    int wrong = 0;
    if (!version || strcmp(version, expected))
        wrong = fprintf(stderr, "the engine is %s and not %s\n", version ? version : "unknown", expected);
    destroy(engine);
    for (uint32_t at = 1; at < _dyld_image_count(); at++) {
        const char *name = _dyld_get_image_name(at);
        if (strncmp(name, "/usr/lib/", 9) && strncmp(name, "/System/", 8) &&
            strncmp(name, arguments[1], strlen(arguments[1])))
            wrong = fprintf(stderr, "the engine loaded %s\n", name);
    }
    return wrong != 0;
}
