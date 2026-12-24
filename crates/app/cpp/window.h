// Developed by @davdxpx
// What Qt has no Rust binding for: the window's setup, the app's peanut and ring, and the pictures the QML asks for by URL.
#pragma once

#include <QtCore/QMap>
#include <QtCore/QObject>
#include <QtCore/QString>
#include <QtCore/QVariant>
#include <QtGui/QPainterPath>
#include <QtQuick/QQuickPaintedItem>

// The app's peanut (dev.peanuts.ui.PeanutArt, 108 units across): a crack runs down it, then its halves swing apart and show the kernels.
class Peanut : public QQuickPaintedItem
{
    Q_OBJECT
    Q_PROPERTY(qreal open READ open WRITE setOpen NOTIFY openChanged)

public:
    explicit Peanut(QQuickItem* parent = nullptr);
    qreal open() const { return m_open; }
    void setOpen(qreal value);
    void paint(QPainter* p) override;

Q_SIGNALS:
    void openChanged();

private:
    void shell(QPainter* p) const;
    QPainterPath seam(qreal end) const;
    qreal m_open = 0;
    QPainterPath m_shell, m_shade, m_left, m_right;
};

// A ring and an arc of span degrees on it, from the top (the window turns it).
class Ring : public QQuickPaintedItem
{
    Q_OBJECT
    Q_PROPERTY(qreal span MEMBER m_span NOTIFY changed)
    Q_PROPERTY(qreal thickness MEMBER m_thickness NOTIFY changed)
    Q_PROPERTY(QColor colour MEMBER m_colour NOTIFY changed)
    Q_PROPERTY(QColor track MEMBER m_track NOTIFY changed)

public:
    explicit Ring(QQuickItem* parent = nullptr);
    void paint(QPainter* p) override;

Q_SIGNALS:
    void changed();

private:
    qreal m_span = 90, m_thickness = 3;
    QColor m_colour = QColor(0xF2, 0xB7, 0x05), m_track = QColor(0, 0, 0, 0);
};

// A session's frame rate as one line over a soft fill, with its scale and a mark at a clear dip (the app's FpsLine).
class FpsLine : public QQuickPaintedItem
{
    Q_OBJECT
    Q_PROPERTY(QVariantList values MEMBER m_values NOTIFY changed)
    Q_PROPERTY(int dip MEMBER m_dip NOTIFY changed)
    Q_PROPERTY(QColor grid MEMBER m_grid NOTIFY changed)
    Q_PROPERTY(QColor words MEMBER m_words NOTIFY changed)
    Q_PROPERTY(QColor line MEMBER m_line NOTIFY changed)
    Q_PROPERTY(QColor behind MEMBER m_behind NOTIFY changed)
    Q_PROPERTY(QString family MEMBER m_family NOTIFY changed)

public:
    explicit FpsLine(QQuickItem* parent = nullptr);
    void paint(QPainter* p) override;

Q_SIGNALS:
    void changed();

private:
    QVariantList m_values;
    int m_dip = -1;
    QColor m_grid, m_words, m_line = QColor(0xFF, 0xD4, 0x3B), m_behind;
    QString m_family;
};

// The window: Qt's application, the QML engine with `backend` and the image providers, Main.qml from the resources. Returns the exit code.
int run_window();

// The pictures of every page, drawn offscreen (QT_QPA_PLATFORM=offscreen) into `folder`: tests and docs/rust-preview. Returns the exit code.
int draw_pictures(const QString& folder);

bool system_dark();
void set_color_scheme(int scheme);
bool system_animations();
void open_url(const QString& url);
void copy_text(const QString& text);
// The session card (the app's SessionCard) as a PNG, or on the clipboard when `file` is empty; false when it was not written.
bool put_session_card(const QMap<QString, QVariant>& facts, bool device, const QString& file);
QString downloads_folder();
// Work runs or not: its progress on the taskbar button (below 0: no count), and the PC stays awake meanwhile. Windows only.
void show_run(bool runs, double fraction);
