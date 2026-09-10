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
    touch "$DEVICE_FIXTURE/trigger"
    sleep 30
    ;;
terminate) exit 0 ;;
uninstall) rm -f "$DEVICE_FIXTURE/installed" ;;
shutdown) rm -f "$DEVICE_FIXTURE/booted" ;;
*) exit 2 ;;
esac
