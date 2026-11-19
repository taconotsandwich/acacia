#!/bin/sh
if [ "$1" = devices ]; then
    printf 'List of devices attached\nfixture-device device\n'
    exit 0
fi
shift 2
case "$1" in
install)
    if [ "$DEVICE_MODE" = install-failure ]; then
        printf 'adb: failed to install %s: Failure [INSTALL_FAILED_INSUFFICIENT_STORAGE]\n' "$4" >&2
        exit 1
    fi
    touch "$DEVICE_FIXTURE/installed"
    if [ "$DEVICE_MODE" = android-install ] || [ "$DEVICE_MODE" = cleanup-failure ]; then
        touch "$DEVICE_FIXTURE/trigger"
        sleep 30
    fi
    ;;
uninstall)
    if [ "$DEVICE_MODE" = cleanup-failure ]; then
        printf 'injected uninstall failure' >&2
        exit 17
    fi
    rm -f "$DEVICE_FIXTURE/installed"
    ;;
shell)
    if [ "$2" = pm ]; then
        test -e "$DEVICE_FIXTURE/installed" || exit 3
        test "$3 $4 $5" = 'grant org.acacia.fixture.acaciatests android.permission.RECORD_AUDIO' || exit 4
        touch "$DEVICE_FIXTURE/permission"
        touch "$DEVICE_FIXTURE/trigger"
        if [ "$DEVICE_MODE" = android-permission-denied ]; then
            printf 'injected permission denial' >&2
            exit 17
        fi
        sleep 30
    fi
    ;;
forward)
    case "$2" in
    --list) cat "$DEVICE_FIXTURE/forwards" ;;
    --remove)
        sed "/ $3 /d" "$DEVICE_FIXTURE/forwards" > "$DEVICE_FIXTURE/next"
        mv "$DEVICE_FIXTURE/next" "$DEVICE_FIXTURE/forwards"
        ;;
    tcp:0)
        printf 'fixture-device tcp:33333 tcp:40123\n' >> "$DEVICE_FIXTURE/forwards"
        touch "$DEVICE_FIXTURE/trigger"
        if [ "$DEVICE_MODE" = malformed-forward ]; then
            printf 'invalid port'
        else
            sleep 30
        fi
        ;;
    *) exit 2 ;;
    esac
    ;;
*) exit 2 ;;
esac
