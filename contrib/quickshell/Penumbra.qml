import QtQuick
import Quickshell.Io

Item {
    id: root
    property var track: null
    property string playbackStatus: "Stopped"
    property var palette: []
    property bool penumbraEnabled: false
    signal penumbraEvent(var event)

    function receive(line) {
        let event;
        try {
            event = JSON.parse(line);
        } catch (error) {
            console.warn("Invalid Penumbra event: " + error.message);
            return;
        }
        switch (event.event) {
        case "track-changed": root.track = event.data; break;
        case "playback-changed": root.playbackStatus = event.data; break;
        case "palette-changed": root.palette = event.data; break;
        case "enabled-changed": root.penumbraEnabled = event.data; break;
        }
        root.penumbraEvent(event);
    }

    Process {
        command: ["penumbra", "watch", "--json"]
        running: true
        stdout: SplitParser {
            onRead: line => root.receive(line)
        }
    }
}
