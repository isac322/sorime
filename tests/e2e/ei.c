// Presses keys and moves the pointer through the EIS interface of KWin.
//
// Reads lines "k CODE 1|0" (key), "m X Y" (pointer) and "b 1|0" (left button) with codes of
// linux/input-event-codes.h. Answers each line with "." once KWin has processed it.
#include <dbus/dbus.h>
#include <libei.h>
#include <linux/input-event-codes.h>
#include <poll.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

static struct ei *ei;
static struct ei_device *keyboard, *pointer;
static bool answered;

static void use(struct ei_device **slot, struct ei_device *device, enum ei_device_capability capability) {
    if (!*slot && ei_device_has_capability(device, capability)) {
        *slot = ei_device_ref(device);
        ei_device_start_emulating(device, 1);
    }
}

static void dispatch(void) {
    struct pollfd fd = {ei_get_fd(ei), POLLIN, 0};
    poll(&fd, 1, -1);
    ei_dispatch(ei);
    struct ei_event *event;
    while ((event = ei_get_event(ei))) {
        switch (ei_event_get_type(event)) {
        case EI_EVENT_SEAT_ADDED:
            ei_seat_bind_capabilities(ei_event_get_seat(event), EI_DEVICE_CAP_KEYBOARD,
                                      EI_DEVICE_CAP_POINTER_ABSOLUTE, EI_DEVICE_CAP_BUTTON, NULL);
            break;
        case EI_EVENT_DEVICE_RESUMED:
            use(&keyboard, ei_event_get_device(event), EI_DEVICE_CAP_KEYBOARD);
            use(&pointer, ei_event_get_device(event), EI_DEVICE_CAP_POINTER_ABSOLUTE);
            break;
        case EI_EVENT_PONG:
            answered = true;
            break;
        case EI_EVENT_DISCONNECT:
            fprintf(stderr, "KWin disconnected\n");
            exit(1);
        default:
            break;
        }
        ei_event_unref(event);
    }
}

static int connect_to_kwin(void) {
    DBusError error = DBUS_ERROR_INIT;
    DBusConnection *bus = dbus_bus_get_private(DBUS_BUS_SESSION, &error);
    if (bus) {
        int capabilities = 63, fd, cookie;
        DBusMessage *call = dbus_message_new_method_call("org.kde.KWin", "/org/kde/KWin/EIS/RemoteDesktop",
                                                         "org.kde.KWin.EIS.RemoteDesktop", "connectToEIS");
        dbus_message_append_args(call, DBUS_TYPE_INT32, &capabilities, DBUS_TYPE_INVALID);
        DBusMessage *reply = dbus_connection_send_with_reply_and_block(bus, call, -1, &error);
        if (reply && dbus_message_get_args(reply, &error, DBUS_TYPE_UNIX_FD, &fd, DBUS_TYPE_INT32, &cookie,
                                           DBUS_TYPE_INVALID))
            return fd; // KWin ends the connection together with `bus`, which stays open.
    }
    fprintf(stderr, "%s\n", error.message);
    exit(1);
}

int main(void) {
    ei = ei_new_sender(NULL);
    ei_configure_name(ei, "sorime-e2e");
    ei_setup_backend_fd(ei, connect_to_kwin());
    while (!keyboard || !pointer)
        dispatch();
    setvbuf(stdout, NULL, _IOLBF, 0);
    puts("ready");

    char line[64];
    while (fgets(line, sizeof line, stdin)) {
        int a, b;
        struct ei_device *device = pointer;
        if (sscanf(line, "k %d %d", &a, &b) == 2)
            ei_device_keyboard_key(device = keyboard, a, b);
        else if (sscanf(line, "m %d %d", &a, &b) == 2)
            ei_device_pointer_motion_absolute(device, a, b);
        else if (sscanf(line, "b %d", &a) == 1)
            ei_device_button_button(device, BTN_LEFT, a);
        ei_device_frame(device, ei_now(ei));

        answered = false;
        struct ei_ping *ping = ei_new_ping(ei);
        ei_ping(ping);
        ei_ping_unref(ping);
        while (!answered)
            dispatch();
        puts(".");
    }
}
