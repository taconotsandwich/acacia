#!/bin/sh
shift
case "$1" in
list)
    if [ -e "$DEVICE_FIXTURE/booted" ]; then state=Booted; else state=Shutdown; fi
    printf '{"devices":{"fixture":[{"udid":"fixture-device","state":"%s","isAvailable":true}]}}\n' "$state"
    ;;
boot)
    touch "$DEVICE_FIXTURE/booted"
    if [ "$DEVICE_MODE" = ios-boot ]; then
        touch "$DEVICE_FIXTURE/trigger"
        sleep 30
    fi
    ;;
bootstatus) exit 0 ;;
install)
    touch "$DEVICE_FIXTURE/installed"
    case "$DEVICE_MODE" in ios-permission*) exit 0 ;; esac
    touch "$DEVICE_FIXTURE/trigger"
    sleep 30
    ;;
privacy)
    test -e "$DEVICE_FIXTURE/installed" || exit 3
    test "$2 $3 $4 $5" = 'fixture-device grant microphone org.acacia.fixture.acaciatests' || exit 4
    touch "$DEVICE_FIXTURE/permission"
    touch "$DEVICE_FIXTURE/trigger"
    if [ "$DEVICE_MODE" = ios-permission-denied ]; then
        printf 'injected permission denial' >&2
        exit 17
    fi
    sleep 30
    ;;
terminate) exit 0 ;;
uninstall) rm -f "$DEVICE_FIXTURE/installed" ;;
shutdown) rm -f "$DEVICE_FIXTURE/booted" ;;
*) exit 2 ;;
esac
