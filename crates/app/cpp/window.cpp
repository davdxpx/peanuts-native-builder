// Developed by @davdxpx
#include "window.h"

#include <QtCore/QByteArray>
#include <QtCore/QDir>
#include <QtCore/QElapsedTimer>
#include <QtCore/QFile>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QTimer>
#include <QtGui/QFont>
#include <QtGui/QFontMetricsF>
#include <QtGui/QGuiApplication>
#include <QtGui/QIcon>
#include <QtGui/QImage>
#include <QtGui/QLinearGradient>
#include <QtGui/QPainter>
#include <QtGui/QPixmap>
#include <QtGui/QClipboard>
#include <QtGui/QDesktopServices>
#include <QtGui/QStyleHints>
#include <QtCore/QStandardPaths>
#include <QtQml/QQmlApplicationEngine>
#include <QtQml/QQmlContext>
#include <QtQml/QQmlComponent>
#include <QtQuick/QQuickItem>
#include <QtQuick/QQuickImageProvider>
#include <QtQuick/QQuickWindow>
#include <QtSvg/QSvgRenderer>

#include "app/src/objects/backend.cxxqt.h"
#include "app/src/objects/build_queue.cxxqt.h"
#include "app/src/objects/entries.cxxqt.h"
#include "app/src/objects/hub.cxxqt.h"
#include "app/src/objects/kit_list.cxxqt.h"
#include "app/src/objects/library.cxxqt.h"
#include "app/src/objects/live_lines.cxxqt.h"
#include "app/src/objects/log.cxxqt.h"
#include "app/src/objects/moves.cxxqt.h"
#include "app/src/objects/reports.cxxqt.h"
#include "app/src/objects/saves.cxxqt.h"
#include "app/src/objects/setup.cxxqt.h"
#include "app/src/objects/storage.cxxqt.h"
#include "app/src/objects/updates.cxxqt.h"
#include "app/src/objects/watch.cxxqt.h"
#include "app/src/objects/watched.cxxqt.h"

#ifdef _WIN32
#include <windows.h>
#include <dwmapi.h>
#include <shobjidl.h>
#else
#include <QtCore/QProcess>
#include <QtGui/QFontDatabase>
#endif

namespace {

// A path of absolute M, C and Z commands.
QPainterPath pathOf(const QString& data)
{
    QPainterPath path;
    QString d = data;
    d.replace(QLatin1String("Z"), QLatin1String("|Z")).replace(QLatin1String("M"), QLatin1String("|M")).replace(QLatin1String("C"), QLatin1String("|C"));
    for (const QString& part : d.split(QLatin1Char('|'), Qt::SkipEmptyParts)) {
        QList<qreal> n;
        for (const QString& v : part.mid(1).split(QLatin1Char(' '), Qt::SkipEmptyParts))
            n.append(v.toDouble());
        if (part.startsWith(QLatin1Char('M')))
            path.moveTo(n[0], n[1]);
        else if (part.startsWith(QLatin1Char('C')))
            path.cubicTo(n[0], n[1], n[2], n[3], n[4], n[5]);
        else if (part.startsWith(QLatin1Char('Z')))
            path.closeSubpath();
    }
    return path;
}

const QPointF ZIG[] = { { 54, 18 }, { 57, 27 }, { 51, 36 }, { 57, 45 }, { 52, 54 }, { 57, 63 }, { 51, 72 }, { 56, 81 }, { 54, 92 } };

QImage drawSvg(const QByteArray& data, QSize size)
{
    QImage image(size, QImage::Format_ARGB32_Premultiplied);
    image.fill(Qt::transparent);
    QPainter p(&image);
    p.setRenderHint(QPainter::Antialiasing);
    QSvgRenderer(data).render(&p);
    return image;
}

QByteArray resource(const QString& path)
{
    QFile f(path);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

// image://icon/<name>/<ink>/<kernel>: an icon of qml/icons, its shell in the ink and its kernel in the kernel colour.
class Icons : public QQuickImageProvider
{
public:
    Icons() : QQuickImageProvider(QQuickImageProvider::Image) { }
    QImage requestImage(const QString& id, QSize*, const QSize& requested) override
    {
        const QStringList parts = id.split(QLatin1Char('/'));
        if (parts.size() != 3)
            return QImage();
        QString svg = QString::fromUtf8(resource(QStringLiteral(":/qml/icons/%1.svg").arg(parts[0])));
        if (svg.isEmpty()) {
            qWarning() << "Missing icon resource:" << parts[0];
            return QImage();
        }
        svg.replace(QLatin1String("var(--pi-kernel, currentColor)"), QLatin1Char('#') + parts[2]).replace(QLatin1String("currentColor"), QLatin1Char('#') + parts[1]);
        return drawSvg(svg.toUtf8(), requested.width() > 0 ? requested : QSize(24, 24));
    }
};

// image://art/<name>: a drawing of qml/art; image://art/tile/<alpha>: the background's repeating tile of peanuts.
class Art : public QQuickImageProvider
{
public:
    Art() : QQuickImageProvider(QQuickImageProvider::Image) { }
    QImage requestImage(const QString& id, QSize*, const QSize& requested) override
    {
        const QString name = id.section(QLatin1Char('/'), 0, 0), alpha = id.section(QLatin1Char('/'), 1);
        if (name != QLatin1String("tile"))
            return drawSvg(resource(QStringLiteral(":/qml/art/%1.svg").arg(name)), requested.width() > 0 ? requested : QSize(108, 108));
        const qreal w = 124, h = 192, peanut = 76;  // one step across, two rows down: BananaGrid's STEP_DP and 2 x ROW_DP
        const qreal scale = requested.width() > 0 ? requested.width() / w : 1.0;
        QImage image(qRound(w * scale), qRound(h * scale), QImage::Format_ARGB32_Premultiplied);
        image.fill(Qt::transparent);
        QSvgRenderer renderer(resource(QStringLiteral(":/qml/art/peanut.svg")));
        QPainter p(&image);
        p.setRenderHint(QPainter::Antialiasing);
        p.scale(scale, scale);
        p.setOpacity(alpha.toInt() / 255.0);
        const qreal half = peanut / 2;
        // every peanut also as its neighbour tiles draw it, so the edges meet
        const struct { qreal y, shift, tilt; } rows[] = { { h / 4, w / 2, 28 }, { 3 * h / 4, 0, -8 } };
        for (const auto& row : rows)
            for (qreal dx : { -w, 0.0, w })
                for (qreal dy : { -h, 0.0, h }) {
                    p.save();
                    p.translate(row.shift + dx, row.y + dy);
                    p.rotate(row.tilt);
                    renderer.render(&p, QRectF(-half, -half, 2 * half, 2 * half));
                    p.restore();
                }
        return image;
    }
};

// The middle of a picture in the shape of `size`, at that size.
QImage filled(const QImage& picture, QSize size)
{
    const QImage big = picture.scaled(size, Qt::KeepAspectRatioByExpanding, Qt::SmoothTransformation);
    return big.copy((big.width() - size.width()) / 2, (big.height() - size.height()) / 2, size.width(), size.height());
}

// image://cover/<key>/<radius> and image://shelf/<app>/<number>/<radius>: a game's picture with round corners (the corners in thousandths
// of its side). Which file a key names is the builder's to say.
class Covers : public QQuickImageProvider
{
public:
    explicit Covers(bool shelf) : QQuickImageProvider(QQuickImageProvider::Image), m_shelf(shelf) { }
    QImage requestImage(const QString& id, QSize*, const QSize& requested) override
    {
        const int side = qMax(1, requested.width());
        QImage out(side, side, QImage::Format_ARGB32_Premultiplied);
        out.fill(Qt::transparent);
        const QStringList parts = id.split(QLatin1Char('/'));
        const QString key = m_shelf ? QStringLiteral("shelf:") + parts.value(0) : parts.value(0);
        const QImage picture(cover_file(key));
        if (picture.isNull())
            return out;
        const qreal radius = side * parts.last().toInt() / 1000.0;
        QPainterPath path;
        path.addRoundedRect(QRectF(0, 0, side, side), radius, radius);
        QPainter p(&out);
        p.setRenderHint(QPainter::Antialiasing);
        p.setBrush(QBrush(filled(picture, QSize(side, side))));
        p.setPen(Qt::NoPen);
        p.drawPath(path);
        return out;
    }

private:
    bool m_shelf;
};

// v over a scale from 0 to its top rate, the scale's two numbers right of it (FpsLine.draw). d: a unit in pixels.
struct LineLook
{
    QColor grid, words, line { 0xFF, 0xD4, 0x3B }, behind { 0x17, 0x13, 0x0C };
    QString family;
    qreal strong = 1;
    int fill = 0x57;
};

void drawFps(QPainter& p, const QVariantList& v, int dip, const QRectF& box, qreal d, const LineLook& look)
{
    qreal most = 0;
    for (const QVariant& x : v)
        most = qMax(most, x.toReal());
    int top = qRound(most);
    for (int usual : { 30, 60, 90, 120 })
        if (most <= usual + 3) {
            top = usual;
            break;
        }
    top = qMax(1, top);
    QFont font(look.family);
    font.setPixelSize(qRound(11 * d * look.strong));
    font.setWeight(QFont::Medium);
    for (int k : { 2, 1 }) {
        const qreal y = box.bottom() - box.height() * k / 2;
        p.setPen(QPen(look.grid, qMax(1.0, d)));
        p.drawLine(QPointF(box.left(), y), QPointF(box.right(), y));
        p.setPen(look.words);
        p.setFont(font);
        p.drawText(QRectF(box.right(), y - 12 * d * look.strong, 31 * d * look.strong, 24 * d * look.strong), Qt::AlignRight | Qt::AlignVCenter, QString::number(top * k / 2));
    }
    const int n = int(v.size());
    if (n < 2)
        return;
    auto at = [&](int i) { return QPointF(box.left() + box.width() * i / (n - 1), box.bottom() - box.height() * qMin(1.05, v[i].toReal() / top)); };
    QPainterPath line(at(0));
    for (int i = 1; i < n; ++i) {
        const QPointF a = at(i - 1), b = at(i);
        const qreal m = (a.x() + b.x()) / 2;
        line.cubicTo(m, a.y(), m, b.y(), b.x(), b.y());
    }
    QPainterPath area = line;
    area.lineTo(box.bottomRight());
    area.lineTo(box.bottomLeft());
    area.closeSubpath();
    QLinearGradient fade(box.topLeft(), box.bottomLeft());
    QColor soft = look.line;
    soft.setAlpha(look.fill);
    fade.setColorAt(0, soft);
    soft.setAlpha(0);
    fade.setColorAt(1, soft);
    p.fillPath(area, fade);
    p.strokePath(line, QPen(look.line, 2 * d * look.strong, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
    if (dip < 0 || dip >= n)
        return;
    p.setPen(QPen(QColor(0xFF, 0x9E, 0x3D), 2 * d * look.strong));
    p.setBrush(look.behind);
    p.drawEllipse(at(dip), 4 * d * look.strong, 4 * d * look.strong);
    p.setBrush(Qt::NoBrush);
}

// The session card, as the app's SessionCard.paint: 2 px for each of the design's units. The report on the device holds no picture of
// the game, so its cover, blurred, is the background.
QImage sessionCard(const QMap<QString, QVariant>& facts, bool device)
{
    const int W = 1310, H = 688, right = W - 52;
    const QString family = QStringLiteral("Segoe UI Variable Display");
    QImage out(W, H, QImage::Format_ARGB32_Premultiplied);
    out.fill(Qt::transparent);
    QPainter p(&out);
    p.setRenderHints(QPainter::Antialiasing | QPainter::SmoothPixmapTransform | QPainter::TextAntialiasing);
    QPainterPath round;
    round.addRoundedRect(QRectF(0, 0, W, H), 44, 44);
    p.setClipPath(round);
    p.fillRect(out.rect(), QColor(0x17, 0x13, 0x0C));
    const QImage cover(facts.value(QStringLiteral("coverFile")).toString());
    if (!cover.isNull()) {
        QImage soft = filled(cover, QSize(82, 43));
        for (const QSize step : { QSize(328, 172), QSize(W, H) })
            soft = soft.scaled(step, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
        p.drawImage(0, 0, soft);
    }
    QLinearGradient shade(0, H, 0, 0);
    const std::pair<qreal, int> stops[] = { { 0, 0xFF }, { 0.3, 0xFF }, { 0.54, 0xD1 }, { 0.78, 0x52 }, { 1, 0x8C } };
    for (const auto& [where, alpha] : stops)
        shade.setColorAt(where, QColor(0x17, 0x13, 0x0C, alpha));
    p.fillRect(out.rect(), shade);

    auto font = [&](int px, bool bold) {
        QFont f(family);
        f.setPixelSize(px);
        f.setWeight(bold ? QFont::Bold : QFont::Medium);
        return f;
    };
    auto say = [&](const QString& text, qreal x, qreal baseline, int px, bool bold, const QColor& colour, bool toLeft = false, bool shadow = true) {
        p.setFont(font(px, bold));
        const qreal at = toLeft ? x - QFontMetricsF(p.font()).horizontalAdvance(text) : x;
        if (shadow) {
            p.setPen(QColor(0, 0, 0, 0x73));
            p.drawText(QPointF(at, baseline + qMax(2.0, px / 25.0)), text);
        }
        p.setPen(colour);
        p.drawText(QPointF(at, baseline), text);
    };
    auto fact = [&](const char* key) { return facts.value(QLatin1String(key)).toString(); };
    auto wide = [&](const QString& text, int px, bool bold) { return QFontMetricsF(font(px, bold)).horizontalAdvance(text); };
    auto fit = [&](const QString& text, int px, bool bold, qreal room) { return QFontMetricsF(font(px, bold)).elidedText(text, Qt::ElideRight, room); };
    const QColor yellow(0xFF, 0xD4, 0x3B), pale(0xF4, 0xEB, 0xD8), quiet(0xD8, 0xCB, 0xAE);

    int x = 52;
    if (!cover.isNull()) {
        const QRectF box(52, 44, 124, 124);
        QPainterPath corners;
        corners.addRoundedRect(box, 28, 28);
        QBrush brush(filled(cover, QSize(124, 124)));
        brush.setTransform(QTransform::fromTranslate(box.x(), box.y()));
        p.fillPath(corners, brush);
        p.strokePath(corners, QPen(QColor(255, 255, 255, 0xD9), 4));
        x = 204;
    }
    const QString average = fact("average"), under = QStringLiteral("fps on average");
    say(average, right, 134, 124, true, yellow, true);
    say(under, right, 178, 28, false, pale, true);
    const qreal room = right - qMax(wide(average, 124, true), wide(under, 28, false)) - 40 - x;
    say(fit(fact("name"), 50, true, room), x, 100, 50, true, Qt::white);
    say(fit(fact("played") + QStringLiteral(", ") + fact("date"), 28, false, room), x, 146, 28, false, pale);

    LineLook look;
    look.grid = QColor(255, 255, 255, 0x33);
    look.words = pale;
    look.family = family;
    look.strong = 1.1;
    look.fill = 0x6B;
    drawFps(p, facts.value(QStringLiteral("line")).toList(), facts.value(QStringLiteral("dip")).toInt(), QRectF(52, 268, right - 68 - 52, 436 - 268), 2, look);

    const QVariantList numbers = facts.value(QStringLiteral("numbers")).toList();
    const qreal each = (right - 52) / qreal(qMax(1, int(numbers.size())));
    for (int i = 0; i < numbers.size(); ++i) {
        const QVariantMap n = numbers[i].toMap();
        say(n.value(QStringLiteral("value")).toString(), 52 + each * i, 526, 40, true, Qt::white);
        say(n.value(QStringLiteral("name")).toString(), 52 + each * i, 560, 24, false, quiet, false, false);
    }
    p.fillRect(QRectF(52, 592, right - 52, 2), QColor(255, 255, 255, 0x29));
    p.drawImage(QPointF(42, 608), drawSvg(resource(QStringLiteral(":/qml/art/peanut.svg")), QSize(56, 56)));
    say(QStringLiteral("Peanuts Native"), 100, 646, 28, true, QColor(0xFF, 0xF1, 0xD2));
    QStringList who;
    if (device && !fact("device").isEmpty())
        who << fact("device");
    if (!fact("how").isEmpty())
        who << fact("how");
    say(fit(who.join(QStringLiteral(", ")), 26, false, right - 340), right, 646, 26, false, quiet, true, false);
    return out;
}

// image://session/<device's serial>/<session>/<1 names the device>: the session card.
class Sessions : public QQuickImageProvider
{
public:
    Sessions() : QQuickImageProvider(QQuickImageProvider::Image) { }
    QImage requestImage(const QString& id, QSize*, const QSize& requested) override
    {
        const QImage card = sessionCard(session_facts(id.section(QLatin1Char('/'), 0, -2)), id.endsWith(QLatin1String("/1")));
        return requested.width() > 0 ? card.scaledToWidth(requested.width(), Qt::SmoothTransformation) : card;
    }
};

// The title bar in the window's own colours (Windows 11 colours it directly; Windows 10 picks dark or light frame).
void colourTitleBar(QQuickWindow* window, const QColor& background, const QColor& text, bool dark)
{
#ifdef _WIN32
    if (QGuiApplication::platformName() != QLatin1String("windows"))
        return;
    const HWND hwnd = reinterpret_cast<HWND>(window->winId());
    const BOOL darkMode = dark ? TRUE : FALSE;
    if (FAILED(DwmSetWindowAttribute(hwnd, 20, &darkMode, sizeof darkMode)))  // DWMWA_USE_IMMERSIVE_DARK_MODE
        DwmSetWindowAttribute(hwnd, 19, &darkMode, sizeof darkMode);  // older Windows 10 1903/1909
    const QColor colours[] = { background, text };
    const DWORD attributes[] = { 35, 36 };  // DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR
    for (int i = 0; i < 2; ++i) {
        const COLORREF value = RGB(colours[i].red(), colours[i].green(), colours[i].blue());
        DwmSetWindowAttribute(hwnd, attributes[i], &value, sizeof value);
    }
#else
    Q_UNUSED(window) Q_UNUSED(background) Q_UNUSED(text) Q_UNUSED(dark)
#endif
}

struct Window
{
    QQmlApplicationEngine engine;
    Backend* backend = nullptr;
    Hub* hub = nullptr;
    QQuickWindow* window = nullptr;
};

// The engine with the builder's objects and the pictures, and Main.qml loaded.
bool open(Window& w)
{
    QQuickWindow::setTextRenderType(QQuickWindow::NativeTextRendering);
    qmlRegisterType<Peanut>("PeanutsBuilder", 1, 0, "Peanut");
    qmlRegisterType<Ring>("PeanutsBuilder", 1, 0, "Ring");
    qmlRegisterType<FpsLine>("PeanutsBuilder", 1, 0, "FpsLine");
    w.backend = new Backend(&w.engine);
    // the objects backend holds, each with the names 1.2's QML reads
    Backend* b = w.backend;
    auto* log = new Log(b);
    register_log(*log);
    b->setLog(log);
    auto* queue = new BuildQueue(b);
    auto* entries = new Entries(queue);
    register_entries(*entries);
    queue->setModel(entries);
    register_build_queue(*queue);
    b->setUpNext(queue);
    auto* library = new Library(b);
    auto* moves = new Moves(library);
    register_moves(*moves);
    library->setMoves(moves);
    register_library(*library);
    b->setLibrary(library);
    auto* storage = new Storage(b);
    register_storage(*storage);
    b->setStorage(storage);
    auto* updates = new Updates(b);
    QObject::connect(updates, &Updates::leave, b, &Backend::leaveWanted);
    register_updates(*updates);
    b->setUpdates(updates);
    auto* hub = new Hub(b);
    register_hub(*hub);
    w.hub = hub;
    b->setHub(hub);
    auto* watch = new Watch(b);
    register_watch(*watch);
    b->setWatch(watch);
    auto* saves = new Saves(b);
    register_saves(*saves);
    b->setSaves(saves);
    auto* reports = new Reports(b);
    auto* live = new LiveLines(reports);
    register_live_lines(*live);
    reports->setLive(live);
    register_reports(*reports);
    b->setReports(reports);
    auto* watched = new Watched(b);
    register_watched(*watched);
    b->setWatched(watched);
    auto* kitList = new KitList(b);
    register_kit_list(*kitList);
    b->setKits(kitList);
    auto* setup = new Setup(b);
    register_setup(*setup);
    b->setSetup(setup);
    QObject::connect(QGuiApplication::styleHints(), &QStyleHints::colorSchemeChanged, b, [b] { look_again(*b); });
    w.engine.addImageProvider(QStringLiteral("icon"), new Icons);
    w.engine.addImageProvider(QStringLiteral("art"), new Art);
    w.engine.addImageProvider(QStringLiteral("cover"), new Covers(false));
    w.engine.addImageProvider(QStringLiteral("shelf"), new Covers(true));
    w.engine.addImageProvider(QStringLiteral("session"), new Sessions);
    w.engine.rootContext()->setContextProperty(QStringLiteral("backend"), w.backend);
    window_ready(*w.backend);  // 1.2's starting values, before Main.qml's bindings read them
    w.engine.load(QUrl(QStringLiteral("qrc:/qml/Main.qml")));
    if (w.engine.rootObjects().isEmpty())
        return false;
    w.window = qobject_cast<QQuickWindow*>(w.engine.rootObjects().first());
    if (w.window == nullptr)
        return false;
    // the kit-download question, over the pages (a sheet 1.2's Main.qml has no place for)
    QQmlComponent sheet(&w.engine, QUrl(QStringLiteral("qrc:/qml/KitsSheet.qml")));
    if (auto* item = qobject_cast<QQuickItem*>(sheet.create(w.engine.rootContext()))) {
        item->setParentItem(w.window->contentItem());
        item->setParent(w.window);
    } else {
        qWarning() << sheet.errors();
    }
    return true;
}

void makeApp(QGuiApplication& app)
{
    QGuiApplication::setApplicationDisplayName(QStringLiteral("Peanuts Native Builder"));
#ifdef _WIN32
    QFont::insertSubstitution(QStringLiteral("Segoe UI Variable Display"), QStringLiteral("Segoe UI"));  // Windows 10
    QFont::insertSubstitution(QStringLiteral("Segoe UI Variable Text"), QStringLiteral("Segoe UI"));
    QFont::insertSubstitution(QStringLiteral("Cascadia Mono"), QStringLiteral("Consolas"));
#else
    // Segoe UI and Cascadia Mono are Windows fonts: the desktop's own sans-serif and monospace fonts stand in (docs/plan/linux.md)
    const QString sans = QFontDatabase::systemFont(QFontDatabase::GeneralFont).family();
    const QString mono = QFontDatabase::systemFont(QFontDatabase::FixedFont).family();
    QFont::insertSubstitution(QStringLiteral("Segoe UI Variable Display"), sans);
    QFont::insertSubstitution(QStringLiteral("Segoe UI Variable Text"), sans);
    QFont::insertSubstitution(QStringLiteral("Cascadia Mono"), mono);
    // the menu entry's name: Wayland desktops find the window's icon by it
    QGuiApplication::setDesktopFileName(QStringLiteral("io.github.davdxpx.PeanutsNativeBuilder"));
#endif
    QIcon icon;
    for (int side : { 16, 20, 24, 32, 40, 48, 64, 256 }) {
        const QString art = side <= 24 ? QStringLiteral("icon-small") : QStringLiteral("icon");  // the badge is not readable below 32
        icon.addPixmap(QPixmap::fromImage(drawSvg(resource(QStringLiteral(":/qml/art/%1.svg").arg(art)), QSize(side, side))));
    }
    app.setWindowIcon(icon);
}

}  // namespace

// ---- What C++ does for the Rust side ----

bool system_dark()
{
    return QGuiApplication::styleHints()->colorScheme() == Qt::ColorScheme::Dark;
}

void set_color_scheme(int scheme)
{
    QGuiApplication::styleHints()->setColorScheme(scheme == 1 ? Qt::ColorScheme::Light : scheme == 2 ? Qt::ColorScheme::Dark : Qt::ColorScheme::Unknown);
}

bool system_animations()
{
#ifdef _WIN32
    BOOL on = TRUE;
    SystemParametersInfoW(0x1042, 0, &on, 0);  // SPI_GETCLIENTAREAANIMATION
    return on != FALSE;
#else
    // Cached once with a short timeout so slow D-Bus/gsettings never stalls the UI thread.
    static bool checked = false;
    static bool enabled = true;
    if (!checked) {
        checked = true;
        QProcess gsettings;
        gsettings.start(QStringLiteral("gsettings"), { QStringLiteral("get"), QStringLiteral("org.gnome.desktop.interface"), QStringLiteral("enable-animations") });
        if (gsettings.waitForFinished(200) && gsettings.readAllStandardOutput().trimmed() == "false")
            enabled = false;
    }
    return enabled;
#endif
}

void open_url(const QString& url)
{
    QDesktopServices::openUrl(url.contains(QLatin1String("://")) ? QUrl(url) : QUrl::fromLocalFile(url));
}

QString downloads_folder()
{
    return QDir::toNativeSeparators(QStandardPaths::writableLocation(QStandardPaths::DownloadLocation));
}

void show_run(bool runs, double fraction)
{
#ifdef _WIN32
    static int shown = -2;  // -2 nothing runs, -1 without a count, else percent
    const int now = !runs ? -2 : fraction < 0 ? -1 : qBound(0, int(fraction * 100), 100);
    if (now == shown || QGuiApplication::platformName() != QLatin1String("windows") || QGuiApplication::topLevelWindows().isEmpty())
        return;
    if ((now == -2) != (shown == -2))
        SetThreadExecutionState(runs ? ES_CONTINUOUS | ES_SYSTEM_REQUIRED : ES_CONTINUOUS);
    shown = now;
    static ITaskbarList3* bar = nullptr;
    if (bar == nullptr && (FAILED(CoCreateInstance(CLSID_TaskbarList, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&bar))) || FAILED(bar->HrInit()))) {
        bar = nullptr;
        return;
    }
    const HWND window = reinterpret_cast<HWND>(QGuiApplication::topLevelWindows().first()->winId());
    bar->SetProgressState(window, now == -2 ? TBPF_NOPROGRESS : now == -1 ? TBPF_INDETERMINATE : TBPF_NORMAL);
    if (now >= 0)
        bar->SetProgressValue(window, ULONGLONG(now), 100);
#else
    Q_UNUSED(fraction)
    static QProcess* inhibitor = nullptr;
    static bool hooked = false;
    if (!hooked && QCoreApplication::instance()) {
        hooked = true;
        QObject::connect(QCoreApplication::instance(), &QCoreApplication::aboutToQuit, [] {
            if (inhibitor) {
                inhibitor->closeWriteChannel();
                if (!inhibitor->waitForFinished(500))
                    inhibitor->terminate();
                delete inhibitor;
                inhibitor = nullptr;
            }
        });
    }
    if (runs && !inhibitor) {
        inhibitor = new QProcess();
        inhibitor->start(QStringLiteral("systemd-inhibit"), {
            QStringLiteral("--what=idle:sleep"),
            QStringLiteral("--who=Peanuts Native Builder"),
            QStringLiteral("--why=Building game pack"),
            QStringLiteral("--mode=block"),
            QStringLiteral("cat"),
        });
        if (!inhibitor->waitForStarted(300)) {
            delete inhibitor;
            inhibitor = nullptr;
        }
    } else if (!runs && inhibitor) {
        inhibitor->closeWriteChannel();
        if (!inhibitor->waitForFinished(500))
            inhibitor->terminate();
        inhibitor->deleteLater();
        inhibitor = nullptr;
    }
#endif
}

void copy_text(const QString& text)
{
    QGuiApplication::clipboard()->setText(text);
}

bool put_session_card(const QMap<QString, QVariant>& facts, bool device, const QString& file)
{
    const QImage card = sessionCard(facts, device);
    if (!file.isEmpty())
        return card.save(file, "PNG");
    QGuiApplication::clipboard()->setImage(card);
    return true;
}

// ---- FpsLine ----

FpsLine::FpsLine(QQuickItem* parent) : QQuickPaintedItem(parent)
{
    setAntialiasing(true);
    connect(this, &FpsLine::changed, this, [this] { update(); });
}

void FpsLine::paint(QPainter* p)
{
    p->setRenderHints(QPainter::Antialiasing | QPainter::TextAntialiasing);
    LineLook look;
    look.grid = m_grid;
    look.words = m_words;
    look.line = m_line;
    look.behind = m_behind;
    look.family = m_family;
    drawFps(*p, m_values, m_dip, QRectF(0, 7, width() - 32, height() - 9), 1, look);
}

// ---- Peanut ----

Peanut::Peanut(QQuickItem* parent) : QQuickPaintedItem(parent)
{
    setAntialiasing(true);
    m_shell = pathOf(QStringLiteral("M54 20C65 20 71 29 69 39C68 46 62 50 58 54C62 58 69 62 70 71C72 82 65 90 54 90C43 90 36 82 38 71"
                                    "C39 62 46 58 50 54C46 50 40 46 39 39C37 29 43 20 54 20Z"));
    m_shade = pathOf(QStringLiteral("M58 54C62 58 69 62 70 71C72 82 65 90 54 90C49 90 45 88 42 85C50 85 59 80 61 70C63 62 60 56 58 54Z"));
    m_left.moveTo(0, 0);
    m_right.moveTo(108, 0);
    for (const QPointF& z : ZIG) {
        m_left.lineTo(z);
        m_right.lineTo(z);
    }
    m_left.lineTo(0, 108);
    m_right.lineTo(108, 108);
    m_left.closeSubpath();
    m_right.closeSubpath();
}

void Peanut::setOpen(qreal value)
{
    value = qBound(0.0, value, 1.0);
    if (value != m_open) {
        m_open = value;
        Q_EMIT openChanged();
        update();
    }
}

void Peanut::paint(QPainter* p)
{
    const qreal side = qMin(width(), height());
    p->setRenderHint(QPainter::Antialiasing);
    p->translate(width() / 2, height() / 2);
    p->scale(side / 108 * 1.16, side / 108 * 1.16);  // the shell is 70 of the 108 units high
    p->translate(-54, -55);
    const qreal crack = qMin(1.0, m_open / 0.4), swing = qMax(0.0, (m_open - 0.4) / 0.6);
    const qreal angle = 30 * swing * swing * (3 - 2 * swing);
    if (swing <= 0) {
        shell(p);  // still closed: one shell, so no hairline shows between two clipped halves
    } else {
        p->save();
        p->setOpacity(p->opacity() * qMin(1.0, swing * 2));
        const QRectF kernels[2][2] = { { { 45, 27, 18, 24 }, { 49, 30, 5, 10 } }, { { 44, 58, 20, 26 }, { 48, 62, 6, 11 } } };
        for (const auto& k : kernels) {
            p->setPen(Qt::NoPen);
            p->setBrush(QColor(0xB5, 0x53, 0x2A));
            p->drawEllipse(k[0]);
            p->setBrush(QColor(0xD9, 0x82, 0x5A));
            p->drawEllipse(k[1]);
        }
        p->restore();
        const std::pair<const QPainterPath*, qreal> halves[] = { { &m_left, -angle }, { &m_right, angle } };
        for (const auto& [half, turn] : halves) {
            p->save();
            p->translate(54, 90);
            p->rotate(turn);
            p->translate(-54, -90);
            p->setClipPath(*half);
            shell(p);
            p->restore();
        }
    }
    if (crack > 0 && swing < 1) {
        p->save();
        p->setClipPath(m_shell);
        p->setOpacity(p->opacity() * (1 - swing));
        p->setPen(QPen(QColor(0x5E, 0x3A, 0x17), 1.8, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
        p->setBrush(Qt::NoBrush);
        p->drawPath(seam(18 + (92 - 18) * crack));
        p->restore();
    }
}

QPainterPath Peanut::seam(qreal end) const
{
    QPainterPath seam(ZIG[0]);
    for (size_t i = 1; i < std::size(ZIG); ++i) {
        const QPointF a = ZIG[i - 1], b = ZIG[i];
        if (b.y() > end) {
            const qreal f = (end - a.y()) / (b.y() - a.y());
            seam.lineTo(a.x() + (b.x() - a.x()) * f, end);
            break;
        }
        seam.lineTo(b);
    }
    return seam;
}

void Peanut::shell(QPainter* p) const
{
    p->setPen(Qt::NoPen);
    p->setBrush(QColor(0xD9, 0xA0, 0x66));
    p->drawPath(m_shell);
    p->setBrush(QColor(0xC0, 0x8A, 0x52));
    p->drawPath(m_shade);
    p->setPen(QPen(QColor(0x8C, 0x5A, 0x2B), 2, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
    p->setBrush(Qt::NoBrush);
    p->drawPath(m_shell);
    p->setPen(Qt::NoPen);
    p->setBrush(QColor(0x8C, 0x5A, 0x2B));
    for (const QRectF& r : { QRectF(48, 27.2, 4.4, 5.6), QRectF(60, 30.7, 3.6, 4.6), QRectF(46, 65.7, 3.6, 4.6), QRectF(59, 72.2, 4.4, 5.6) })
        p->drawEllipse(r);
}

// ---- Ring ----

Ring::Ring(QQuickItem* parent) : QQuickPaintedItem(parent)
{
    setAntialiasing(true);
    connect(this, &Ring::changed, this, [this] { update(); });
}

void Ring::paint(QPainter* p)
{
    const qreal inset = m_thickness / 2 + 0.5;
    const QRectF box(inset, inset, width() - 2 * inset, height() - 2 * inset);
    p->setRenderHint(QPainter::Antialiasing);
    p->setPen(QPen(m_track, m_thickness));
    p->drawEllipse(box);
    p->setPen(QPen(m_colour, m_thickness, Qt::SolidLine, Qt::RoundCap));
    p->drawArc(box, 90 * 16, int(-m_span * 16));
}

// ---- The window ----

int run_window()
{
    int argc = 1;
    char name[] = "PeanutsBuilder";
    char* argv[] = { name, nullptr };
    qputenv("QT_QUICK_CONTROLS_STYLE", "Basic");
#ifdef _WIN32
    SetCurrentProcessExplicitAppUserModelID(L"Peanuts.NativeBuilder");
#endif
    QGuiApplication app(argc, argv);
    makeApp(app);
    Window w;
    if (!open(w))
        return 1;
    QQuickWindow* window = w.window;
    Backend* backend = w.backend;
    auto titleBar = [window, backend] {
        const bool dark = backend->property("dark").toBool();
        colourTitleBar(window, window->color(), QColor(dark ? 0xFFF1D2 : 0x3B2A1A), dark);
    };
    titleBar();
    QObject::connect(window, &QQuickWindow::colorChanged, window, titleBar);
    QObject::connect(backend, &Backend::finished, window, [window] { window->alert(0); });
    QObject::connect(w.hub, &Hub::arrived, window, [window] { window->alert(0); });  // never takes the focus
    // what the builder's threads did, taken in every 80 ms (as 1.2)
    auto* drainer = new QTimer(backend);
    drainer->setInterval(80);
    QObject::connect(drainer, &QTimer::timeout, backend, [backend] { drain(*backend); });
    drainer->start();
    QObject::connect(backend, &Backend::leaveWanted, window, &QWindow::close);
    const int code = app.exec();
    window_closed(*backend);
    return code;
}

int draw_pictures(const QString& folder)
{
    int argc = 1;
    char name[] = "PeanutsBuilder";
    char* argv[] = { name, nullptr };
    qputenv("QT_QUICK_CONTROLS_STYLE", "Basic");
    QGuiApplication app(argc, argv);
    makeApp(app);
    Window w;
    if (!open(w))
        return 1;
    drain(*w.backend);
    QDir().mkpath(folder);
    auto settle = [](int ms) {
        QElapsedTimer t;
        t.start();
        while (t.elapsed() < ms)
            QCoreApplication::processEvents(QEventLoop::AllEvents, 20);
    };
    // <folder>/shown.json: values of the backend the pictures show in place of this PC's, such as a chosen game
    QFile list(folder + QStringLiteral("/shown.json"));
    const QVariantMap shown = list.open(QIODevice::ReadOnly) ? QJsonDocument::fromJson(list.readAll()).object().toVariantMap() : QVariantMap();
    auto showList = [&] {
        for (auto it = shown.begin(); it != shown.end(); ++it)
            w.backend->setProperty(it.key().toUtf8().constData(), it.value());
    };
    const QStringList pages = picture_pages();
    for (const QString& theme : { QStringLiteral("Light"), QStringLiteral("Dark") }) {
        QMetaObject::invokeMethod(w.backend, "setPref", Q_ARG(QString, QStringLiteral("theme")), Q_ARG(QVariant, theme));
        for (const QString& page : pages) {
            w.window->setProperty("page", page);
            showList();
            // Settings also tall, so its Kits and Library sections are seen
            QList<QSize> sizes { QSize(1440, 900), QSize(900, 860) };
            if (page == QLatin1String("settings"))
                sizes.append(QSize(1440, 1900));
            for (const QSize size : sizes) {
                w.window->resize(size);
                settle(700);
                const QString file = QStringLiteral("%1/builder-%2%3%4.png").arg(folder, page, theme == QLatin1String("Dark") ? QStringLiteral("-dark") : QString(),
                                                                                  size.width() == 900 ? QStringLiteral("-900") : size.height() > 900 ? QStringLiteral("-tall") : QString());
                w.window->grabWindow().save(file);
            }
        }
        // the two that need a click: kits that download, and a session's card
        const QString dark = theme == QLatin1String("Dark") ? QStringLiteral("-dark") : QString();
        w.window->resize(1440, 900);
        w.window->setProperty("page", QStringLiteral("games"));
        QObject* kits = w.backend->property("kits").value<QObject*>();
        const QVariant idle = kits->property("work");
        showList();
        const QVariantList games = w.backend->property("profiles").toMap().value(QStringLiteral("games")).toList();
        if (games.size() > 5) {
            QVariantMap items;
            for (int i : { 1, 3, 5 })
                items.insert(games[i].toMap().value(QStringLiteral("app")).toString(), QVariantMap { { QStringLiteral("fraction"), i == 1 ? 0.62 : 0.0 }, { QStringLiteral("words"), i == 1 ? QStringLiteral("930 KB of 1.5 MB") : QStringLiteral("Waiting") } });
            kits->setProperty("work", QVariantMap { { QStringLiteral("busy"), true }, { QStringLiteral("title"), QStringLiteral("Downloading build kit 2 of 4") }, { QStringLiteral("words"), games[1].toMap().value(QStringLiteral("name")).toString() + QStringLiteral(", 930 KB of 1.5 MB") }, { QStringLiteral("fraction"), 0.4 }, { QStringLiteral("items"), items } });
            settle(700);
            w.window->grabWindow().save(QStringLiteral("%1/builder-games-loading%2.png").arg(folder, dark));
            kits->setProperty("work", idle);
        }
        if (QObject* tests = w.window->findChild<QObject*>(QStringLiteral("tests")); tests && !games.isEmpty()) {
            QVariant tried = games.first();
            for (const QVariant& g : games)
                if (g.toMap().value(QStringLiteral("tests")).toMap().value(QStringLiteral("count")).toInt() > tried.toMap().value(QStringLiteral("tests")).toMap().value(QStringLiteral("count")).toInt())
                    tried = g;
            QMetaObject::invokeMethod(tests, "show", Q_ARG(QVariant, tried));
            settle(700);
            w.window->grabWindow().save(QStringLiteral("%1/builder-tests%2.png").arg(folder, dark));
            QMetaObject::invokeMethod(tests, "close");
            settle(300);
        }
        const QVariantMap sessions = w.backend->property("reports").value<QObject*>()->property("sessions").toMap();
        QObject* sheet = w.window->findChild<QObject*>(QStringLiteral("sessionCard"));
        for (auto device = sessions.begin(); sheet && device != sessions.end(); ++device) {
            const QVariantList played = device.value().toList();
            if (played.isEmpty())
                continue;
            w.window->setProperty("page", QStringLiteral("devices"));
            QMetaObject::invokeMethod(sheet, "show", Q_ARG(QVariant, device.key()), Q_ARG(QVariant, played.first()));
            settle(900);
            w.window->grabWindow().save(QStringLiteral("%1/builder-session-card%2.png").arg(folder, dark));
            QMetaObject::invokeMethod(sheet, "close");
            if (QObject* report = w.window->findChild<QObject*>(QStringLiteral("testReport"))) {
                QMetaObject::invokeMethod(report, "show", Q_ARG(QVariant, device.key()), Q_ARG(QVariant, played.first()));
                settle(700);
                w.window->grabWindow().save(QStringLiteral("%1/builder-test-report%2.png").arg(folder, dark));
                report->setProperty("status", QStringLiteral("playable"));
                QString text;
                QMetaObject::invokeMethod(w.backend->property("reports").value<QObject*>(), "testReport", Q_RETURN_ARG(QString, text), Q_ARG(QString, device.key() + QLatin1Char('/') + played.first().toMap().value(QStringLiteral("id")).toString()), Q_ARG(QString, QStringLiteral("playable")));
                report->setProperty("report", text);
                settle(500);
                w.window->grabWindow().save(QStringLiteral("%1/builder-test-report-ready%2.png").arg(folder, dark));
                QMetaObject::invokeMethod(report, "close");
            }
            settle(300);
            break;
        }
    }
    return 0;
}
