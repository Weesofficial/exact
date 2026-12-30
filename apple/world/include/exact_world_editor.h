/* A UTF-8 draft with a half-open mark in UTF-16 units. Two zeros commit.
   An empty commit cancels. Delete removes one scalar beside the cursor. */
bool exact_world_surface_text(ExactWorldHandle *handle, const uint8_t *text, size_t len,
                              size_t start, size_t end);
bool exact_world_surface_delete(ExactWorldHandle *handle, bool forward);

/* The insertion point in canvas points, as x, y and line height. */
bool exact_world_surface_cursor(ExactWorldHandle *handle, float *out);
