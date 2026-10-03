# Always ready
ready:

# Reports the missing widget
missing:
    @echo "no widget attached"
    @exit 77

# Fails outright
broken:
    @echo "widget driver crashed"
    @exit 3
