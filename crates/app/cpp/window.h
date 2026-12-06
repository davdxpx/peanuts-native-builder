// Developed by @davdxpx
// What Qt has no Rust binding for: the window's setup, the app's peanut and ring, and the pictures the QML asks for by URL.
#pragma once

#include <QtCore/QObject>
#include <QtCore/QString>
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

// The window: Qt's application, the QML engine with `backend` and the image providers, Main.qml from the resources. Returns the exit code.
int run_window();

// The pictures of every page, drawn offscreen (QT_QPA_PLATFORM=offscreen) into `folder`: tests and docs/rust-preview. Returns the exit code.
int draw_pictures(const QString& folder);

bool system_dark();
void set_color_scheme(int scheme);
bool system_animations();
void open_url(const QString& url);
void copy_text(const QString& text);
QString downloads_folder();
