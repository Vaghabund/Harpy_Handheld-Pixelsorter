#!/bin/bash
# Background update script - runs after app exits
# Args: $1 = project path, $2 = service name

PROJECT_PATH="$1"
SERVICE_NAME="$2"

echo "=========================================="
echo "Harpy Update - Background Rebuild"
echo "Date: $(date)"
echo "=========================================="

# Wait a moment for the app to fully exit
echo "Waiting for app to exit..."
sleep 3

cd "$PROJECT_PATH" || {
    echo "ERROR: Failed to change to directory $PROJECT_PATH"
    exit 1
}

# Present while the checkout may be newer than the binary. The app then keeps
# offering the update, even after a failed build or a power cut.
INCOMPLETE_MARKER="target/.update-incomplete"

echo "Pulling latest code..."
# The device never carries intentional local edits, so force the checkout to
# match origin/main (a plain pull fails on any stray local change).
# Untracked/ignored files such as sorted_images/ and ups_config.toml are kept.
if ! { git fetch origin main && mkdir -p target && touch "$INCOMPLETE_MARKER" && git reset --hard origin/main; }; then
    echo "ERROR: Git update failed - restarting service with existing binary"
    sudo systemctl restart "$SERVICE_NAME"
    exit 1
fi

echo "Rebuilding application (this may take 5-10 minutes)..."
if ! cargo build --release; then
    echo "ERROR: Build failed - restarting service with existing binary"
    sudo systemctl restart "$SERVICE_NAME"
    exit 1
fi

rm -f "$INCOMPLETE_MARKER"
echo "Build complete! Restarting service..."
sudo systemctl restart "$SERVICE_NAME"

echo "Update complete at $(date)"
echo "=========================================="
