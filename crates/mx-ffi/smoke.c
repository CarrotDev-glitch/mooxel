#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "mx.h"
int main(void) {
    MxSession *s = mx_open("{\"schema\":\"motionforge.template\",\"version\":2,\"name\":\"c\",\"duration\":6,\"layers\":[]}");
    assert(s);
    assert(mx_apply(s, "{\"SetDuration\":{\"seconds\":9}}") == 0);
    assert(mx_apply(s, "nonsense") == -1 && strlen(mx_last_error()) > 0);
    char *out = mx_export(s);
    assert(strstr(out, "\"duration\":9"));
    mx_string_free(out);
    assert(mx_undo(s) == 0 && mx_undo(s) == -1 && mx_redo(s) == 0);
    assert(mx_save(s) == -1);
    assert(mx_save_as(s, "smoke-project") == 0 && mx_undo(s) == 0 && mx_save(s) == 0);
    mx_close(s);
    s = mx_load("smoke-project");
    assert(s && mx_redo(s) == 0);
    mx_close(s);
    assert(mx_open("bad") == NULL);
    puts("C ABI ok");
    return 0;
}
